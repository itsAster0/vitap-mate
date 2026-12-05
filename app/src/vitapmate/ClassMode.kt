package vitapmate

import vitapmate.ui.startSafely
import android.app.AutomaticZenRule
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.service.notification.Condition
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import com.composables.icons.lucide.BellOff
import com.composables.icons.lucide.ExternalLink
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.SettingChange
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
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberOnResume

/**
 * Settings → In class (Android 10+, off by default): a Do Not Disturb rule of the app's own
 * ("In class", priority only) that is on while a class from the cached timetable is on, or an
 * exam from the cached schedule (from its reporting time to its end), as Rust's `now` says. An
 * inexact alarm ([LiveUpdateReceiver]) flips it at each start and end, so it can be a few minutes late; the
 * student can change or remove the rule in Android's Modes. Flows `classmode.*`.
 */
object ClassMode {
    private val CONDITION: Uri = Uri.parse("condition://vitapmate/class")

    fun supported(): Boolean = Build.VERSION.SDK_INT >= 29

    /** Whether the student gave the app Do Not Disturb access. */
    fun granted(context: Context): Boolean = context.getSystemService(NotificationManager::class.java).isNotificationPolicyAccessGranted

    /** Opens Android's Do Not Disturb access setting. */
    fun allow(context: Context) { context.startSafely(Intent(android.provider.Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS), "classmode") }

    /** Brings the rule and the shared alarm in step with the setting and Rust's `now`. */
    suspend fun refresh(context: Context, flowName: String) {
        if (!supported()) return
        flow(flowName) { f ->
            val app = context.applicationContext
            Settings.ensureLoaded(app)
            val on = AppStore.flow.value.settings.classMode
            val at = clockMs()
            val now = offMain("classmode", "timetable", f) { AppCore.await().now(f, at) }
            now?.let { offMain("classmode", "alarm", f) { LiveUpdates.alarm(app, it, at) } }
            val quiet = now?.quiet
            offMain("classmode", "rule", f) {
                if (!granted(app)) return@offMain
                apply(app.getSystemService(NotificationManager::class.java), app, on, quiet)
                Log.info("classmode", "rule", f, mapOf("on" to "${on && quiet != null}"))
            }
        }
    }

    private fun apply(manager: NotificationManager, app: Context, on: Boolean, quiet: String?) {
        val id = manager.automaticZenRules.entries.firstOrNull { it.value.conditionId == CONDITION }?.key
        if (!on) {
            if (id != null) manager.removeAutomaticZenRule(id)
            return
        }
        // A rule made before Android 15's typed rules is updated once, in place.
        val rule = id?.also { if (Build.VERSION.SDK_INT >= 35 && manager.getAutomaticZenRule(it)?.type != AutomaticZenRule.TYPE_SCHEDULE_TIME) manager.updateAutomaticZenRule(it, inClass(app)) }
            ?: manager.addAutomaticZenRule(inClass(app))
        manager.setAutomaticZenRuleState(rule, Condition(CONDITION, quiet ?: "No class now", if (quiet != null) Condition.STATE_TRUE else Condition.STATE_FALSE))
    }

    /** The "In class" rule: on Android 15+ a time-schedule mode with its icon and what turns it on. */
    private fun inClass(app: Context): AutomaticZenRule {
        val settings = ComponentName(app, MainActivity::class.java)
        if (Build.VERSION.SDK_INT < 35) return AutomaticZenRule("In class", null, settings, CONDITION, null, NotificationManager.INTERRUPTION_FILTER_PRIORITY, true)
        return AutomaticZenRule.Builder("In class", CONDITION)
            .setConfigurationActivity(settings)
            .setInterruptionFilter(NotificationManager.INTERRUPTION_FILTER_PRIORITY)
            .setType(AutomaticZenRule.TYPE_SCHEDULE_TIME)
            .setIconResId(R.drawable.tile_class)
            .setTriggerDescription("During your classes, and exams from reporting time")
            .build()
    }
}

/**
 * Settings → In class: the switch, and while Android hasn't given the app Do Not Disturb access a
 * row that opens that system setting (asked for when the switch is turned on).
 */
@Composable
fun ClassModeSetting() {
    if (!ClassMode.supported()) return
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val haptics = rememberHaptics()
    // Read again on return from the system setting, and the rule with it.
    val granted by rememberOnResume(true) { ClassMode.granted(context) }
    LaunchedEffect(Foreground.resumes) { ClassMode.refresh(context, "classmode.settings") }
    val allow = { ClassMode.allow(context) }
    val onNow = Settings.current.classMode
    val set = { on: Boolean ->
        Settings.set(SettingChange.ClassMode(on))
        haptics.toggle(on)
        if (on && !granted) allow() else scope.launch { ClassMode.refresh(context, "classmode.settings") }
        scope.logAction("settings.class_mode", "ui.settings", "class mode ${if (on) "on" else "off"}")
    }
    ListGroup("In class", footer = "Uses your saved timetable and exam schedule. Android may switch it on or off a few minutes late.") {
        GroupItem(
            "Silence during classes and exams",
            "settings.class_mode",
            Lucide.BellOff,
            "Do Not Disturb is on during each class, and for an exam from reporting time until it ends",
            onClick = { set(!onNow) },
            trailing = { ItemSwitch(onNow, { set(it) }) },
            on = onNow,
        )
        if (onNow && !granted) GroupItem(
            "Allow Do Not Disturb access",
            "settings.class_mode.allow",
            Lucide.ExternalLink,
            "Allow Vitap Mate so it can silence your phone during classes",
            onClick = allow,
            tone = AppTheme.tones.warning,
        )
    }
}
