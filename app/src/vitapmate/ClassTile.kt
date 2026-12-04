package vitapmate

import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.text.format.DateFormat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.ClassUp
import vitapmate.core.SettingChange
import vitapmate.data.AppCore
import vitapmate.data.AppScope
import vitapmate.data.offMain
import vitapmate.data.Settings
import vitapmate.data.attempt
import vitapmate.data.clockMs
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.clock

/**
 * Quick Settings tile for In class ([ClassMode]): active while it is on, with the class on now or
 * the next one today from the cached timetable. A tap switches it as the in-app switch does, and
 * opens Android's Do Not Disturb access when the app doesn't have it yet. Flow `tile.class`.
 */
class ClassTile : TileService() {
    override fun onStartListening() = update(toggle = false)

    override fun onClick() = update(toggle = true)

    private fun update(toggle: Boolean) {
        val app = applicationContext
        AppScope.launch {
            flow("tile.class") { f ->
                Settings.load(app)
                AppCore.start(app)
                if (toggle && ClassMode.supported()) {
                    val on = !Settings.current.classMode
                    Settings.set(SettingChange.ClassMode(on))
                    Log.info("classmode", "tile", f, mapOf("on" to "$on"))
                    if (on && !withContext(Dispatchers.IO) { ClassMode.granted(app) }) allow() else ClassMode.refresh(app, "classmode.tile")
                }
                val next = attempt { withContext(Dispatchers.IO) { next(f) } }
                    .onFailure { Log.warn("classmode", "tile: timetable unavailable: ${it::class.simpleName}", f) }.getOrNull()
                val tile = qsTile ?: return@flow
                tile.label = "In class"
                tile.state = when {
                    !ClassMode.supported() -> Tile.STATE_UNAVAILABLE
                    Settings.current.classMode -> Tile.STATE_ACTIVE
                    else -> Tile.STATE_INACTIVE
                }
                if (Build.VERSION.SDK_INT >= 29) tile.subtitle = next ?: "No more classes today"
                offMain("classmode", "tile") { tile.updateTile() }
            }
        }
    }

    /** The class on now ("… · until 10:50") or the next one today ("… · 11:00"), or null. */
    private suspend fun next(f: String): String? {
        val now = AppCore.await().now(f, clockMs())
        val up = now.classUp as? ClassUp.Up ?: return null
        if (up.day != now.today) return null
        val s = up.slot
        val h24 = DateFormat.is24HourFormat(applicationContext)
        val time = if (up.onNow) "until ${clock(s.end, h24)}" else clock(s.start, h24)
        return listOf(s.name, listOf(s.block, s.room).filter { it.isNotEmpty() }.joinToString(" "), time).filter { it.isNotEmpty() }.joinToString(" · ")
    }

    /** Android's Do Not Disturb access, with the shade collapsed. */
    private fun allow() {
        val intent = Intent(android.provider.Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        runCatching {
            if (Build.VERSION.SDK_INT >= 34) startActivityAndCollapse(PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE))
            else @Suppress("DEPRECATION") startActivityAndCollapse(intent)
        }.onFailure { Log.warn("classmode", "tile: open failed: ${it::class.simpleName}") }
    }
}
