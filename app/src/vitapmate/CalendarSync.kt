package vitapmate

import vitapmate.ui.startSafely
import android.Manifest
import android.content.ContentProviderOperation
import android.content.ContentResolver
import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.CalendarContract.ACCOUNT_TYPE_LOCAL
import android.provider.CalendarContract.AUTHORITY
import android.provider.CalendarContract.CALLER_IS_SYNCADAPTER
import android.provider.CalendarContract.Calendars
import android.provider.CalendarContract.Events
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import com.composables.icons.lucide.CalendarSync as CalendarSyncIcon
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import java.util.TimeZone
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import vitapmate.core.CalendarRow
import vitapmate.core.SettingChange
import vitapmate.core.SyncEvent
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.offMain
import vitapmate.data.Foreground
import vitapmate.data.Settings
import vitapmate.data.attempt
import vitapmate.data.clockMs
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.observability.logAction
import vitapmate.ui.AppTheme
import vitapmate.ui.GroupItem
import vitapmate.ui.ItemSwitch
import vitapmate.ui.ListGroup
import vitapmate.ui.Palette
import vitapmate.ui.rememberHaptics

/**
 * Settings → Calendar (off by default): the next two weeks of classes, the dated exam papers and
 * the academic calendar's holidays, exam and no-class days, written from the cache into a local
 * "Vitap Mate" calendar on the phone (CalendarContract), so Google Calendar, watches and assistants
 * show them. Each event carries a stable key (SYNC_DATA1) and a sync writes only the difference
 * (Rust's `calendar_plan`); turning it off deletes the calendar. Runs on turning on, on opening the app and
 * after each background sync. Flow `calendar.sync`, log src `calendar`.
 */
object CalendarSync {
    private const val NAME = "Vitap Mate"
    private val PERMISSIONS = arrayOf(Manifest.permission.READ_CALENDAR, Manifest.permission.WRITE_CALENDAR)
    private val IST: TimeZone = TimeZone.getTimeZone("Asia/Kolkata")
    private val PROJECTION = arrayOf(Events._ID, Events.SYNC_DATA1, Events.TITLE, Events.DTSTART, Events.DTEND, Events.ALL_DAY, Events.EVENT_LOCATION, Events.DESCRIPTION)

    /** One sync at a time, so two can't insert the same events. */
    private val lock = Mutex()

    fun granted(context: Context): Boolean = PERMISSIONS.all { ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED }

    /** Brings the calendar in step with the cache; off (and logged) once the permission is gone. */
    suspend fun sync(context: Context, flowName: String = "calendar.sync", unattended: Boolean = false) {
        attempt { Settings.awaitLoaded() }.onFailure { return }
        if (!AppStore.flow.value.settings.calendarSync) return
        val app = context.applicationContext
        flow(flowName, unattended) { f ->
            offMain("calendar", "sync", f) {
                lock.withLock {
                    if (!granted(app)) {
                        Settings.set(SettingChange.CalendarSync(false))
                        return@withLock Log.warn("calendar", "permission revoked, turned off", f)
                    }
                    val c = attempt { AppCore.await() }
                        .onFailure { Log.warn("calendar", "cache unavailable: ${it::class.simpleName}", f) }.getOrNull() ?: return@withLock
                    val cr = app.contentResolver
                    val cal = calendarId(cr) ?: create(cr)
                    val rows = cr.query(Events.CONTENT_URI, PROJECTION, "${Events.CALENDAR_ID}=? AND ${Events.DELETED}=0", arrayOf("$cal"), null)?.use { c ->
                        buildList {
                            while (c.moveToNext()) add(CalendarRow(c.getLong(0), c.getString(1)?.let { SyncEvent(it, c.getString(2).orEmpty(), c.getLong(3), c.getLong(4), c.getInt(5) == 1, c.getString(6).orEmpty(), c.getString(7).orEmpty()) }))
                        }
                    }.orEmpty()
                    val d = c.calendarPlan(f, clockMs(), rows)
                    val uri = Events.CONTENT_URI.asAdapter()
                    val ops = ArrayList<ContentProviderOperation>()
                    d.insert.mapTo(ops) { ContentProviderOperation.newInsert(uri).withValues(values(cal, it)).build() }
                    d.update.mapNotNullTo(ops) { r -> r.event?.let { ContentProviderOperation.newUpdate(ContentUris.withAppendedId(uri, r.id)).withValues(values(cal, it)).build() } }
                    d.delete.mapTo(ops) { ContentProviderOperation.newDelete(ContentUris.withAppendedId(uri, it)).build() }
                    ops.chunked(200).forEach { cr.applyBatch(AUTHORITY, ArrayList(it)) }
                    Log.info("calendar", "synced", f, mapOf("inserted" to "${d.insert.size}", "updated" to "${d.update.size}", "deleted" to "${d.delete.size}"))
                }
            }
        }
    }

    /** Deletes the app's calendar and its events (turning it off). */
    suspend fun remove(context: Context) = flow("calendar.remove") { f ->
        val app = context.applicationContext
        offMain("calendar", "remove", f) {
            lock.withLock {
                if (!granted(app)) return@withLock Log.warn("calendar", "no permission, calendar left", f)
                val cr = app.contentResolver
                val n = calendarId(cr)?.let { cr.delete(ContentUris.withAppendedId(Calendars.CONTENT_URI.asAdapter(), it), null, null) } ?: 0
                Log.info("calendar", "removed", f, mapOf("calendars" to "$n"))
            }
        }
    }

    private fun values(cal: Long, e: SyncEvent) = ContentValues().apply {
        put(Events.CALENDAR_ID, cal)
        put(Events.SYNC_DATA1, e.key)
        put(Events.TITLE, e.title)
        put(Events.DTSTART, e.start)
        put(Events.DTEND, e.end)
        put(Events.ALL_DAY, if (e.allDay) 1 else 0)
        // All-day events are UTC midnights, as CalendarContract wants them.
        put(Events.EVENT_TIMEZONE, if (e.allDay) "UTC" else IST.id)
        put(Events.EVENT_LOCATION, e.location)
        put(Events.DESCRIPTION, e.description)
        put(Events.AVAILABILITY, if (e.allDay) Events.AVAILABILITY_FREE else Events.AVAILABILITY_BUSY)
    }

    /** As the calendar's own (local) sync adapter: needed to create calendars and write SYNC_DATA1. */
    private fun Uri.asAdapter(): Uri = buildUpon()
        .appendQueryParameter(CALLER_IS_SYNCADAPTER, "true")
        .appendQueryParameter(Calendars.ACCOUNT_NAME, NAME)
        .appendQueryParameter(Calendars.ACCOUNT_TYPE, ACCOUNT_TYPE_LOCAL)
        .build()

    private fun calendarId(cr: ContentResolver): Long? = cr.query(
        Calendars.CONTENT_URI, arrayOf(Calendars._ID), "${Calendars.ACCOUNT_TYPE}=? AND ${Calendars.ACCOUNT_NAME}=?", arrayOf(ACCOUNT_TYPE_LOCAL, NAME), null,
    )?.use { if (it.moveToFirst()) it.getLong(0) else null }

    /** Read only for the student: the next sync would undo an edit. */
    private fun create(cr: ContentResolver): Long = ContentUris.parseId(
        cr.insert(
            Calendars.CONTENT_URI.asAdapter(),
            ContentValues().apply {
                put(Calendars.ACCOUNT_NAME, NAME)
                put(Calendars.ACCOUNT_TYPE, ACCOUNT_TYPE_LOCAL)
                put(Calendars.NAME, NAME)
                put(Calendars.CALENDAR_DISPLAY_NAME, NAME)
                put(Calendars.CALENDAR_COLOR, Palette.Default.accent.toArgb())
                put(Calendars.CALENDAR_ACCESS_LEVEL, Calendars.CAL_ACCESS_READ)
                put(Calendars.OWNER_ACCOUNT, NAME)
                put(Calendars.CALENDAR_TIME_ZONE, IST.id)
                put(Calendars.VISIBLE, 1)
                put(Calendars.SYNC_EVENTS, 1)
            },
        ) ?: error("calendar not created"),
    )

    /**
     * Settings → Calendar: the switch asks for calendar access first; refused, it stays off and a
     * row opens the app's system settings, where access can still be given.
     */
    @Composable
    fun Setting() {
        val context = LocalContext.current
        val scope = rememberCoroutineScope()
        val haptics = rememberHaptics()
        var refused by remember { mutableStateOf(false) }
        // Read again on return from the system setting.
        val allowed = remember(Foreground.resumes) { granted(context) }
        val onNow = Settings.current.calendarSync
        val turn = { on: Boolean ->
            Settings.set(SettingChange.CalendarSync(on))
            haptics.toggle(on)
            scope.launch { if (on) sync(context) else remove(context) }
            scope.logAction("settings.calendar_sync", "ui.settings", "calendar sync ${if (on) "on" else "off"}")
        }
        val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { result ->
            val ok = result.isNotEmpty() && result.values.all { it }
            scope.logAction("settings.calendar_permission", "ui.settings", "calendar permission", mapOf("granted" to "$ok"))
            refused = !ok
            if (ok) turn(true)
        }
        val set = { on: Boolean -> if (on && !granted(context)) ask.launch(PERMISSIONS) else turn(on) }
        ListGroup("Calendar", footer = "Adds a \"Vitap Mate\" calendar on this phone using your saved schedule. Turning this off deletes that calendar.") {
            GroupItem(
                "Add to my calendar",
                "settings.calendar_sync",
                Lucide.CalendarSyncIcon,
                if (refused && !allowed) "Stays off without calendar access" else "Classes for the next two weeks, exams and holidays, in Google Calendar and on your watch",
                onClick = { set(!onNow) },
                trailing = { ItemSwitch(onNow, { set(it) }) },
                on = onNow,
            )
            if (refused && !allowed) GroupItem(
                "Allow calendar access",
                "settings.calendar_sync.allow",
                Lucide.ExternalLink,
                "Open Permissions, allow Calendar, then come back and turn this on",
                onClick = { context.startSafely(Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)), "calendar") },
                tone = AppTheme.tones.warning,
            )
        }
    }
}
