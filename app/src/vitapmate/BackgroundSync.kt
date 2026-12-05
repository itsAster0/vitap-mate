package vitapmate

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.Dispatchers
import vitapmate.data.offMain
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import vitapmate.core.Change
import vitapmate.core.ChangeKind
import vitapmate.core.ChangesAction
import vitapmate.core.DevAction
import vitapmate.core.SyncKind
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.AppStore
import vitapmate.data.Settings
import vitapmate.data.coreFlow
import vitapmate.data.enforceStoreCap
import vitapmate.core.activitySave
import vitapmate.observability.Inspector
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.OtpAutofill

/**
 * Settings → Background sync: a WorkManager job every [Settings.syncHours] (on a network) that
 * fetches VTOP's pages (`Core.sync`), so Rust records what changed, then notifies about the
 * changes of the kinds switched on. Offered only while OTP auto-fill works; a run whose OTP can't
 * be filled stops quietly and marks sync paused (Rust's sync health) until a run goes through.
 * Flow `sync.background`, log src `sync`.
 */
object BackgroundSync {
    private const val WORK = "vtop_sync"
    /** Before channels were per kind; deleted when notifying. */
    private const val OLD_CHANNEL = "changes"
    private val debugRegistered = AtomicBoolean(false)

    /**
     * Whether it can be turned on: OTP auto-fill is set up and ready; for mail forwarding, an OTP
     * got through or Gmail's confirmation arrived (the student may also mark setup done).
     */
    fun available(): Boolean = OtpAutofill.state.backgroundSyncAvailable()

    /** Schedules or cancels the job to match the settings; call after any of them changes. */
    fun apply(context: Context) {
        val work = WorkManager.getInstance(context)
        val settings = AppStore.flow.value.settings
        if (!settings.backgroundSync) {
            work.cancelUniqueWork(WORK)
            return
        }
        val hours = settings.syncHours.toLong()
        val request = PeriodicWorkRequestBuilder<SyncWorker>(hours, TimeUnit.HOURS)
            .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
            .setInitialDelay(hours, TimeUnit.HOURS)
            .build()
        work.enqueueUniquePeriodicWork(WORK, ExistingPeriodicWorkPolicy.UPDATE, request)
    }

    /** When WorkManager plans the next scheduled run (epoch ms), or null when none is planned. */
    suspend fun nextRunAt(context: Context): Long? = withContext(Dispatchers.IO) {
        // The Flow, not the ListenableFuture: Guava (with AppFunctions) hides that class from the compiler.
        WorkManager.getInstance(context).getWorkInfosForUniqueWorkFlow(WORK).first()
            .firstOrNull { !it.state.isFinished }?.nextScheduleTimeMillis?.takeIf { it in 1 until Long.MAX_VALUE }
    }

    /** One run now, as a scheduled one would (Developer → Run background sync now). */
    fun runNow(context: Context) {
        WorkManager.getInstance(context).enqueueUniqueWork(
            "${WORK}_now",
            ExistingWorkPolicy.REPLACE,
            OneTimeWorkRequestBuilder<SyncWorker>().setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()).build(),
        )
    }

    /**
     * Debuggable builds only: `adb shell am broadcast -a vitapmate.SYNC_NOW -p com.vitap_pal.app`
     * starts [runNow], for testing without tapping through Developer; with `--ez simulate true`
     * it first rolls the saved pages back (Developer → Simulate VTOP changes).
     */
    fun registerDebugTrigger(context: Context) {
        val app = context.applicationContext
        if (app.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE == 0) return
        if (!debugRegistered.compareAndSet(false, true)) return
        val receiver = object : android.content.BroadcastReceiver() {
            override fun onReceive(c: Context, intent: Intent) {
                if (!intent.getBooleanExtra("simulate", false)) return runNow(app)
                AppScope.launch {
                    coreFlow("dev.simulate_changes") { core, f -> core.devAction(f, DevAction.SimulateChanges) }
                    runNow(app)
                }
            }
        }
        val filter = android.content.IntentFilter("vitapmate.SYNC_NOW")
        if (Build.VERSION.SDK_INT >= 33) app.registerReceiver(receiver, filter, Context.RECEIVER_EXPORTED) else app.registerReceiver(receiver, filter)
    }

    /** A sample change through [notify] (Developer → Show a test notification). */
    fun notifyTest(context: Context) {
        notify(
            context,
            listOf(Change("test", ChangeKind.ATTENDANCE, System.currentTimeMillis(), "Sample course (Theory)", "Attendance posted · 1 class present, now 92%", null, null, false)),
        )
    }

    /**
     * Posts one notification per kind for [changes] (newest first), each on its kind's channel (so
     * the student can mute marks but keep attendance): tapping opens the inbox, "Open …" the page,
     * "Mark as seen" clears the inbox's new count ([SeenReceiver]). Returns true when posted.
     */
    internal fun notify(context: Context, changes: List<Change>): Boolean {
        if (changes.isEmpty()) return false
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return false
        val manager = context.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.deleteNotificationChannel(OLD_CHANNEL)
            for (kind in ChangeKind.entries) {
                manager.createNotificationChannel(
                    NotificationChannel(channelOf(kind), channelNameOf(kind), NotificationManager.IMPORTANCE_DEFAULT).apply {
                        description = "${pluralLabelOf(kind).replaceFirstChar { it.uppercase() }} on VTOP"
                    },
                )
            }
        }
        fun openPage(id: String, request: Int) = PendingIntent.getActivity(
            context, request,
            Intent(context, MainActivity::class.java).putExtra(MainActivity.OPEN, id).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val open = openPage(MainActivity.OPEN_INBOX, 0)
        val seen = PendingIntent.getBroadcast(context, 0, Intent(context, SeenReceiver::class.java), PendingIntent.FLAG_IMMUTABLE)
        for ((kind, list) in changes.groupBy { it.kind }) {
            val title = if (list.size == 1) list[0].title else "${list.size} ${pluralLabelOf(kind)}"
            // One change: its text in full; several: a line each.
            val style = if (list.size == 1) NotificationCompat.BigTextStyle().bigText(list[0].body)
            else NotificationCompat.InboxStyle().also { s -> list.take(6).forEach { s.addLine("${it.title} · ${it.body}") } }
            val page = pageOf(kind)
            val n = NotificationCompat.Builder(context, channelOf(kind))
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(title)
                .setContentText(list[0].body)
                .setStyle(style)
                .setContentIntent(open)
                .addAction(0, "Open ${featureById(page)?.label ?: page}", openPage(page, kind.ordinal + 1))
                .addAction(0, "Mark as seen", seen)
                .setAutoCancel(true)
                .build()
            NotificationManagerCompat.from(context).notify(kind.ordinal + 100, n)
        }
        return true
    }
}

private fun channelOf(kind: ChangeKind) = "changes.${kind.name.lowercase()}"

private fun channelNameOf(kind: ChangeKind) = when (kind) {
    ChangeKind.FILES -> "Course files"
    else -> kind.name.lowercase().replaceFirstChar { it.uppercase() }
}

private fun pluralLabelOf(kind: ChangeKind) = when (kind) {
    ChangeKind.ATTENDANCE -> "attendance updates"
    ChangeKind.MARKS -> "marks updates"
    ChangeKind.TIMETABLE -> "timetable updates"
    ChangeKind.EXAMS -> "exam updates"
    ChangeKind.GRADES -> "grade updates"
    ChangeKind.OUTING -> "outing updates"
    ChangeKind.FILES -> "new course files"
    ChangeKind.CALENDAR -> "calendar updates"
}

/** A change notification's "Mark as seen": every change counts as seen, and the notifications go. */
class SeenReceiver : android.content.BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pending = goAsync()
        val app = context.applicationContext
        AppScope.launch {
            try {
                Settings.ensureLoaded(app)
                AppCore.start(app)
                flow("notify.seen") { f -> withContext(Dispatchers.IO) { AppCore.await().changesAction(f, ChangesAction.MarkAllSeen) } }
                offMain("notify", "cancel") { ChangeKind.entries.forEach { NotificationManagerCompat.from(app).cancel(it.ordinal + 100) } }
            } finally {
                pending.finish()
            }
        }
    }
}

class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val app = applicationContext
        Settings.ensureLoaded(app)
        AppCore.start(app)
        if (!AppStore.flow.value.settings.backgroundSync) {
            Log.info("sync", "skipped: background sync is off")
            return Result.success()
        }
        flow("sync.background", unattended = true) { f ->
            val core = AppCore.await()
            AppStore.awaitSync()
            withContext(Dispatchers.IO) { core.pauseSyncIfBlocked(f) }?.let { reason ->
                Log.info("sync", "skipped: ${reason::class.simpleName}", f)
                return@flow
            }
            // Rust fills in the OTP and keeps the health: a code that won't come or a rejected
            // password pauses it, a run that fetched something clears it.
            val result = flow("sync.background.pages", unattended = true) { p ->
                AppCore.await().sync(p, SyncKind.BACKGROUND, PAGE_TIMEOUT_MS.toULong())
            }
            Widgets.refresh(app)
            CalendarSync.sync(app, unattended = true)
            // Rust filters by persisted watermark (24 h default) and enabled kinds; advance once posted.
            val batch = withContext(Dispatchers.IO) { AppCore.await().changesToNotify(f) }
            val posted = BackgroundSync.notify(app, batch.changes)
            LiveUpdates.outings(app, "live.sync")
            if (posted || batch.changes.isEmpty()) {
                withContext(Dispatchers.IO) { AppCore.await().changesAction(f, ChangesAction.MarkNotified(batch.watermarkMs)) }
            }
            val notified = if (posted) batch.changes.size else 0
            Log.info("sync", "background done", f, mapOf("outcome" to result.outcome.name.lowercase(), "fetched" to "${result.fetched}", "notified" to "$notified"))
            withContext(Dispatchers.IO) { activitySave(app.cacheDir.path, Inspector.startedAt) }
            enforceStoreCap(f)
        }
        return Result.success()
    }

    private companion object {
        /** Each page's limit: short, so a slow VTOP ends the run instead of draining battery. */
        const val PAGE_TIMEOUT_MS = 20_000L
    }
}
