package vitapmate

import android.Manifest
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.text.SpannableString
import android.text.Spanned
import android.text.format.DateFormat
import androidx.annotation.RequiresApi
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.ClassAdvice
import vitapmate.core.ClassKind
import vitapmate.core.ClassSlot
import vitapmate.core.Core
import vitapmate.core.ExamNow
import vitapmate.core.LiveClass
import vitapmate.core.LiveUpdateKind
import vitapmate.core.Now
import vitapmate.core.NowPaper
import vitapmate.core.OutingRequest
import vitapmate.core.OutingStanding
import vitapmate.core.OutingUpdate
import vitapmate.core.ScheduledPaper
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.offMain
import vitapmate.data.AppScope
import vitapmate.data.Settings
import vitapmate.data.attempt
import vitapmate.data.clockMs
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.clock

/**
 * Settings → Live updates (Android 16+, off by default): promoted ongoing notifications in
 * `ProgressStyle` on their own channel. The class on now (or next) from the cached timetable, with
 * its room and a bar until it ends, then the next one, gone after the day's last class; and an
 * outing request while VTOP has it pending, then approved or rejected once a fetched outing page
 * says so. The class one carries the course's attendance advice, in Android 17's caution or
 * danger colour when it is close to 75%. On an exam day, an exam paper from an hour before its
 * start until its end, in place of the class one. Classes, exams and outings each have their own
 * switch (`Settings.liveUpdatesOff`); Rust leaves a kind that is off out of `Now` and hides its
 * outings, so a redraw cancels it. What shows and when to redraw are Rust's (`now.rs`); an
 * inexact alarm ([LiveUpdateReceiver]) redraws them. Flows `live.*`.
 */
object LiveUpdates {
    private const val CHANNEL = "live"
    private const val CLASS_ID = 300
    private const val EXAM_ID = 301
    private const val EXTRA_REQUEST_PROMOTED_ONGOING = "android.requestPromotedOngoing"

    fun supported(): Boolean = Build.VERSION.SDK_INT >= 36

    fun promotable(context: Context): Boolean =
        Build.VERSION.SDK_INT >= 36 && context.getSystemService(NotificationManager::class.java).canPostPromotedNotifications()

    private fun allowed(context: Context) = supported() && AppStore.flow.value.settings.liveUpdates &&
        context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    suspend fun refresh(context: Context, flowName: String) = flow(flowName) { f -> offMain("live", "class", f) {
        val app = context.applicationContext
        val manager = app.getSystemService(NotificationManager::class.java)
        if (!allowed(app)) {
            if (supported()) manager.activeNotifications.forEach { if (it.notification.channelId == CHANNEL) manager.cancel(it.id) }
            return@offMain
        }
        channel(manager)
        val at = clockMs()
        val now = cached(f, "now") { c -> c.now(f, at) } ?: return@offMain
        val exam = now.examNow
        val live = now.liveClass
        if (exam != null) postExam(app, manager, exam, at) else manager.cancel(EXAM_ID)
        if (exam == null && live != null) post(app, manager, live, at) else manager.cancel(CLASS_ID)
        alarm(app, now, at)
        Log.info("live", "class", f, mapOf("showing" to if (exam != null) "exam" else live?.let { if (it.onNow) "now" else "next" } ?: "none"))
    } }

    suspend fun outings(context: Context, flowName: String) = flow(flowName) { f -> offMain("live", "outings", f) {
        val app = context.applicationContext
        if (!allowed(app)) return@offMain
        val updates = cached(f, "outings") { c -> c.outingUpdates(f) } ?: return@offMain
        val manager = app.getSystemService(NotificationManager::class.java)
        channel(manager)
        for (u in updates) when (u) {
            is OutingUpdate.Show -> postOuting(app, manager, u.key, u.request)
            is OutingUpdate.Hide -> manager.cancel(outingId(u.key))
        }
    } }

    private suspend fun <T> cached(f: String, what: String, read: (Core) -> T): T? =
        attempt { withContext(Dispatchers.IO) { read(AppCore.await()) } }.onFailure { Log.warn("live", "$what unavailable: ${it::class.simpleName}", f) }.getOrNull()

    fun preview(context: Context) {
        val app = context.applicationContext
        if (!allowed(app)) return
        val manager = app.getSystemService(NotificationManager::class.java)
        channel(manager)
        val at = System.currentTimeMillis()
        val min = 60_000L
        // The kinds that are on; all of them when every one is off, so the preview still shows something.
        val settings = AppStore.flow.value.settings
        val kinds = LiveUpdateKind.entries.filter { settings.liveUpdateEnabled(it) }.ifEmpty { LiveUpdateKind.entries }
        fun slot(start: Int, name: String, block: String, room: String, code: String) = ClassSlot(0, start, start + 50, "", name, ClassKind.THEORY, room, block, code, "", null)
        if (LiveUpdateKind.TIMETABLE in kinds) post(app, manager, LiveClass(slot(600, "Data Structures", "AB1", "204", "A1"), true, slot(660, "Operating Systems", "CB", "312", "B1"), at - 25 * min, at + 25 * min, ClassAdvice("Attend 3", true)), at)
        val paper = ScheduledPaper("B1.theory", "B1", "Operating Systems", ClassKind.THEORY, "ETH", "B1", null, 600, 690, 585, "FN", "AB1-204", "R6 · C6", "36")
        if (LiveUpdateKind.EXAMS in kinds) postExam(app, manager, ExamNow(NowPaper("CAT-II", paper, 0, 690, at + 20 * min, at + 110 * min), at - 40 * min), at)
        if (LiveUpdateKind.OUTINGS in kinds) postOuting(app, manager, "preview", OutingRequest("preview", vitapmate.core.OutingKind.GENERAL, "Vijayawada", "Shopping", "Approved", OutingStanding.APPROVED, "APPROVED", listOf(vitapmate.core.OutingWhen("Out", "Sat 14 Nov, 9:00 AM")), "IN 4 DAYS", null, null))
    }

    private fun channel(manager: NotificationManager) {
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, "Live updates", NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = "Current and upcoming classes, exams and outing updates"
                setSound(null, null)
                enableVibration(false)
            },
        )
    }

    private fun post(context: Context, manager: NotificationManager, c: LiveClass, at: Long) {
        if (Build.VERSION.SDK_INT < 36) return
        val h24 = DateFormat.is24HourFormat(context)
        val slot = c.slot
        val advice = c.advice?.text
        val semantic = if (advice == null || Build.VERSION.SDK_INT < 37) null else if (c.advice!!.danger) Notification.SEMANTIC_STYLE_DANGER else Notification.SEMANTIC_STYLE_CAUTION
        val text = SpannableString(listOfNotNull(
            advice,
            place(slot),
            slot.slot.ifEmpty { null },
            "${clock(slot.start, h24)} – ${clock(slot.end, h24)}",
            c.then?.let { "then ${it.name} at ${clock(it.start, h24)}" + (place(it)?.let { p -> " in $p" } ?: "") },
        ).joinToString(" · "))
        val length = ((c.toMs - c.fromMs) / 60_000).toInt().coerceAtLeast(1)
        val bar = Notification.ProgressStyle.Segment(length)
        if (semantic != null && Build.VERSION.SDK_INT >= 37) {
            try {
                text.setSpan(Notification.createSemanticStyleAnnotation(semantic), 0, advice!!.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                bar.setSemanticStyle(semantic)
            } catch (_: LinkageError) {
                // Keep posting on OEM builds that omit Android 17 semantic notification styling.
            }
        }
        val style = Notification.ProgressStyle()
            .setProgressSegments(listOf(bar))
            .setProgress(((at - c.fromMs) / 60_000).toInt().coerceIn(0, length))
            .setStyledByProgress(true)
        val n = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(if (c.onNow) slot.name else "Next: ${slot.name}")
            .setContentText(text)
            .setSubText(if (c.onNow) "In class now" else "Next class")
            .setStyle(style)
            .setShortCriticalText(place(slot) ?: clock(slot.start, h24))
            .setWhen(wall(c.toMs, at))
            .setShowWhen(true)
            .setUsesChronometer(true)
            .setChronometerCountDown(true)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .requestPromoted()
            .setCategory(Notification.CATEGORY_EVENT)
            // Gone on its own if the next alarm is late.
            .setTimeoutAfter(c.toMs - at + 10 * 60_000L)
            .setContentIntent(open(context, "timetable", CLASS_ID))
            .build()
        manager.notify(CLASS_ID, n)
    }

    private fun postExam(context: Context, manager: NotificationManager, e: ExamNow, at: Long) {
        if (Build.VERSION.SDK_INT < 36) return
        val p = e.paper
        val startMs = p.startMs ?: return
        val endMs = p.endMs ?: return
        val start = p.paper.start ?: return
        val h24 = DateFormat.is24HourFormat(context)
        val started = at >= startMs
        val title = SpannableString("${p.exam}: ${p.paper.name}")
        val lead = ((startMs - e.fromMs) / 60_000).toInt().coerceAtLeast(1)
        val length = ((endMs - startMs) / 60_000).toInt().coerceAtLeast(1)
        val wait = Notification.ProgressStyle.Segment(lead)
        val sitting = Notification.ProgressStyle.Segment(length)
        val points = listOf(Notification.ProgressStyle.Point(lead), Notification.ProgressStyle.Point(lead + length))
        if (Build.VERSION.SDK_INT >= 37) {
            try {
                title.setSpan(Notification.createSemanticStyleAnnotation(Notification.SEMANTIC_STYLE_INFO), 0, p.exam.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                sitting.setSemanticStyle(Notification.SEMANTIC_STYLE_INFO)
                points.forEach { it.setSemanticStyle(Notification.SEMANTIC_STYLE_INFO) }
            } catch (_: LinkageError) {
                // Keep posting on OEM builds that omit Android 17 semantic notification styling.
            }
        }
        val style = Notification.ProgressStyle()
            .setProgressSegments(listOf(wait, sitting))
            .setProgressPoints(points)
            .setProgress(((at - e.fromMs) / 60_000).toInt().coerceIn(0, lead + length))
            .setStyledByProgress(true)
        val text = listOfNotNull(
            p.paper.venue,
            p.paper.seat?.let { "Seat $it" },
            "${clock(start, h24)} – ${clock(p.end ?: start, h24)}",
            p.paper.reporting?.takeIf { !started }?.let { "report by ${clock(it, h24)}" },
        ).joinToString(" · ")
        val n = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(text)
            .setSubText(if (started) "Exam in progress" else "Exam soon")
            .setStyle(style)
            .setShortCriticalText(p.paper.venue ?: clock(start, h24))
            .setWhen(wall(if (started) endMs else startMs, at))
            .setShowWhen(true)
            .setUsesChronometer(true)
            .setChronometerCountDown(true)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .requestPromoted()
            .setCategory(Notification.CATEGORY_EVENT)
            .setTimeoutAfter(endMs - at + 10 * 60_000L)
            .setContentIntent(open(context, "exams", EXAM_ID))
            .build()
        manager.notify(EXAM_ID, n)
    }

    private fun place(slot: ClassSlot): String? = listOf(slot.block, slot.room).filter { it.isNotBlank() }.joinToString(" ").ifEmpty { null }

    private fun postOuting(context: Context, manager: NotificationManager, key: String, r: OutingRequest) {
        if (Build.VERSION.SDK_INT < 36) return
        val pending = r.standing == OutingStanding.PENDING
        val word = when (r.standing) {
            OutingStanding.PENDING -> "pending"
            OutingStanding.APPROVED -> "approved"
            OutingStanding.REJECTED -> "rejected"
            OutingStanding.OTHER -> r.status.lowercase()
        }
        val semantic = if (Build.VERSION.SDK_INT >= 37) when (r.standing) {
            OutingStanding.APPROVED -> Notification.SEMANTIC_STYLE_SAFE
            OutingStanding.REJECTED -> Notification.SEMANTIC_STYLE_DANGER
            OutingStanding.PENDING -> Notification.SEMANTIC_STYLE_CAUTION
            OutingStanding.OTHER -> Notification.SEMANTIC_STYLE_UNSPECIFIED
        } else null
        val kind = when (r.kind) {
            vitapmate.core.OutingKind.WEEKEND -> "Weekend outing"
            vitapmate.core.OutingKind.VACATION -> "Vacation"
            vitapmate.core.OutingKind.GENERAL -> "Outing"
        }
        val title = SpannableString("$kind $word")
        val decided = Notification.ProgressStyle.Segment(1)
        if (semantic != null && Build.VERSION.SDK_INT >= 37) {
            try {
                title.setSpan(Notification.createSemanticStyleAnnotation(semantic), kind.length + 1, title.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                if (!pending) decided.setSemanticStyle(semantic)
            } catch (_: LinkageError) {
                // Keep posting on OEM builds that omit Android 17 semantic notification styling.
            }
        }
        val style = Notification.ProgressStyle()
            .setProgressSegments(listOf(Notification.ProgressStyle.Segment(1), decided))
            .setProgress(if (pending) 1 else 2)
            .setStyledByProgress(true)
        val b = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(listOfNotNull(r.place.ifEmpty { null }, r.`when`.firstOrNull()?.text).joinToString(" · "))
            .setSubText(r.status)
            .setStyle(style)
            .setShortCriticalText(word.replaceFirstChar { it.uppercase() })
            .setOngoing(true)
            .setOnlyAlertOnce(pending)
            .requestPromoted()
            .setCategory(Notification.CATEGORY_STATUS)
            .setContentIntent(open(context, "outing", outingId(key)))
        if (!pending) b.setAutoCancel(true).setTimeoutAfter(60 * 60_000L)
        manager.notify(outingId(key), b.build())
    }

    private fun outingId(key: String) = 400 + (key.hashCode() and 0xffff)

    private fun open(context: Context, feature: String, request: Int) = PendingIntent.getActivity(
        context, request,
        Intent(context, MainActivity::class.java).putExtra(MainActivity.OPEN, feature).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    fun alarm(context: Context, now: Now, at: Long) {
        val alarms = context.getSystemService(AlarmManager::class.java)
        val intent = PendingIntent.getBroadcast(context, 0, Intent(context, LiveUpdateReceiver::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val wake = now.wakeAtMs
        if (wake == null) {
            alarms.cancel(intent)
        } else {
            val triggerAt = wall(wake, at)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && alarms.canScheduleExactAlarms()) {
                alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, intent)
            } else {
                alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, triggerAt, intent)
            }
        }
    }

    /** The wall clock at [ms] of the timetable's clock read at [at] (they differ by the debug clock shift). */
    private fun wall(ms: Long, at: Long): Long = System.currentTimeMillis() + (ms - at)

    /**
     * Requests promoted ongoing display: `setRequestPromotedOngoing` was added in Android 16.1
     * (`BAKLAVA_1`), while Android 16.0 reads `android.requestPromotedOngoing` from extras.
     */
    private fun Notification.Builder.requestPromoted(): Notification.Builder {
        if (Build.VERSION.SDK_INT >= 36 && Build.VERSION.SDK_INT_FULL >= Build.VERSION_CODES_FULL.BAKLAVA_1) {
            try {
                return Api361.requestPromoted(this)
            } catch (_: LinkageError) {
                // Fall back to the extra on OEM builds missing the 36.1 method.
            }
        }
        return addExtras(Bundle(1).apply { putBoolean(EXTRA_REQUEST_PROMOTED_ONGOING, true) })
    }

    @RequiresApi(36)
    private object Api361 {
        fun requestPromoted(builder: Notification.Builder): Notification.Builder =
            builder.setRequestPromotedOngoing(true)
    }
}

/** The class update's alarm and [ClassMode]'s, and after a reboot or an update (alarms don't survive them). */
class LiveUpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pending = goAsync()
        val app = context.applicationContext
        AppScope.launch {
            try {
                Settings.ensureLoaded(app)
                AppCore.start(app)
                LiveUpdates.refresh(app, "live.alarm")
                ClassMode.refresh(app, "classmode.alarm")
                Widgets.refresh(app)
            } finally {
                pending.finish()
            }
        }
    }
}
