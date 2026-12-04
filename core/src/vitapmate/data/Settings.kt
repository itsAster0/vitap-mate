package vitapmate.data

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.mutableStateOf
import androidx.core.content.edit
import vitapmate.domain.ChangeKind
import vitapmate.domain.OtpSource
import vitapmate.domain.PrefValue
import vitapmate.domain.SettingChange
import vitapmate.core.SettingsListener
import vitapmate.core.SettingsStore
import vitapmate.domain.ThemeMode
import vitapmate.domain.TimetableViewMode
import vitapmate.domain.TunableKey
import vitapmate.domain.defaultSettings
import vitapmate.domain.legacyPrefKeys
import vitapmate.domain.navTabsNormalize
import vitapmate.domain.settingsPrefKeys
import vitapmate.domain.tunables
import vitapmate.observability.Log
import vitapmate.domain.Settings as RustSettings

/**
 * App settings as Compose-observable state, mirroring Rust's [SettingsStore] (`files/settings.json`).
 * Rust is the single owner; this object holds a view of the last snapshot and forwards every write.
 */
object Settings {
    @Volatile private var store: SettingsStore? = null
    private val state = mutableStateOf(defaultSettings())

    const val WALLPAPER = "wallpaper"

    private fun applyChange(change: SettingChange, fallback: (RustSettings) -> RustSettings) {
        val s = store
        state.value = if (s != null) s.set(change) else fallback(state.value)
    }

    /** Whether attendance shows how many classes can be skipped. */
    var showSkipAdvice: Boolean
        get() = state.value.showSkipAdvice
        set(value) = applyChange(SettingChange.ShowSkipAdvice(value)) { it.copy(showSkipAdvice = value) }

    /** Whether app-computed totals, GPAs, projections, cross-page joins and calculators are shown. */
    var calculatedInsights: Boolean
        get() = state.value.calculatedInsights
        set(value) = applyChange(SettingChange.CalculatedInsights(value)) { it.copy(calculatedInsights = value) }

    /** Whether skip advice is active: requires [calculatedInsights] to be on too. */
    val effectiveSkipAdvice: Boolean get() = state.value.effectiveSkipAdvice()

    /**
     * Whether Connected apps' note "storage stayed on because you saved your password" was read
     * (or the student chose storage there): it shows once.
     */
    var storageNoteSeen: Boolean
        get() = state.value.storageNoteSeen
        set(value) = applyChange(SettingChange.StorageNoteSeen(value)) { it.copy(storageNoteSeen = value) }

    /**
     * Which one fills in VTOP's OTP: one at a time. Set when one is set up or connected, or chosen
     * with "Use this for OTPs"; null before either is. The other stays set up, on standby.
     */
    var otpSource: OtpSource?
        get() = state.value.otpSource
        set(value) = applyChange(SettingChange.OtpSource(value)) { it.copy(otpSource = value) }

    /** Haptic feedback on taps, toggles, refreshes and results (the system's touch feedback setting still applies). */
    var haptics: Boolean
        get() = state.value.haptics
        set(value) = applyChange(SettingChange.Haptics(value)) { it.copy(haptics = value) }

    /**
     * The Flutter app's "Auto Refresh": pages fetch on their own (on open, when old, on return to
     * the app, the open-app sweep). Off, only a page with nothing saved fetches by itself.
     */
    var autoRefresh: Boolean
        get() = state.value.autoRefresh
        set(value) = applyChange(SettingChange.AutoRefresh(value)) { it.copy(autoRefresh = value) }

    /** Failures of work the student didn't ask for (auto refresh, the sweep) show as toasts too; off, they only log. */
    var showBackgroundErrors: Boolean
        get() = state.value.showBackgroundErrors
        set(value) = applyChange(SettingChange.ShowBackgroundErrors(value)) { it.copy(showBackgroundErrors = value) }

    /** The timetable's view; the Flutter app's key and values (anything else, like the removed "daily" view, opens the agenda). */
    var timetableView: TimetableViewMode
        get() = state.value.timetableView
        set(value) = applyChange(SettingChange.TimetableView(value)) { it.copy(timetableView = value) }

    /** Light, dark, or as the phone is set. */
    var themeMode: ThemeMode
        get() = state.value.themeMode
        set(value) = applyChange(SettingChange.ThemeMode(value)) { it.copy(themeMode = value) }

    /** The colours: [WALLPAPER], a palette's name (the design module's `Palette`), or null for the default. */
    var colorChoice: String?
        get() = state.value.colorChoice
        set(value) = applyChange(SettingChange.ColorChoice(value)) { it.copy(colorChoice = value) }

    /** Black backgrounds in dark mode (OLED screens). */
    var pureBlack: Boolean
        get() = state.value.pureBlack
        set(value) = applyChange(SettingChange.PureBlack(value)) { it.copy(pureBlack = value) }

    /** Settings → Appearance → Display size: one of Rust's `displaySizes()`. */
    var displaySize: Int
        get() = state.value.displaySize
        set(value) = applyChange(SettingChange.DisplaySize(value)) { it.copy(displaySize = value) }

    /** The student's chosen avatar photo (a file in the app's private files), or null for the initial. */
    var avatarPath: String?
        get() = state.value.avatarPath
        set(value) = applyChange(SettingChange.AvatarPath(value)) { it.copy(avatarPath = value) }

    /**
     * The nav bar's tabs, feature ids in order (Rust's rules: at most 5, always "more").
     * Ids of features that no longer exist may be in it; the app skips them.
     */
    val navTabs: List<String> get() = state.value.navTabs

    fun setNavTabs(ids: List<String>) = applyChange(SettingChange.NavTabs(ids)) { it.copy(navTabs = navTabsNormalize(ids)) }

    /**
     * Developer listed in Settings, as on Android: turned on by tapping the version 7 times,
     * off from the switch at the top of Developer. Kept across launches.
     */
    var developerEnabled: Boolean
        get() = state.value.developerEnabled
        set(value) = applyChange(SettingChange.DeveloperEnabled(value)) { it.copy(developerEnabled = value) }

    /** Developer → Inspect Traffic: from the next launch, VTOP requests use the Wi-Fi proxy and trust user CAs. */
    var inspectTraffic: Boolean
        get() = state.value.inspectTraffic
        set(value) = applyChange(SettingChange.InspectTraffic(value)) { it.copy(inspectTraffic = value) }

    /**
     * Developer → HttpEngine, on by default: from the next launch, on Android 14+ (where the
     * phone has HttpEngine) and with Inspect Traffic off, requests go through `AndroidHttpEngine`
     * (HTTP/3 where the server offers it); otherwise the platform's HttpURLConnection.
     */
    var httpEngine: Boolean
        get() = state.value.httpEngine
        set(value) = applyChange(SettingChange.HttpEngine(value)) { it.copy(httpEngine = value) }

    /**
     * Background sync (WorkManager, every [syncHours]): off by default, and offered only while OTP
     * auto-fill works, since nobody can type a code in the background.
     */
    var backgroundSync: Boolean
        get() = state.value.backgroundSync
        set(value) = applyChange(SettingChange.BackgroundSync(value)) { it.copy(backgroundSync = value) }

    /** Live updates (Android 16+): the class on now and outing requests as promoted notifications; off by default. */
    var liveUpdates: Boolean
        get() = state.value.liveUpdates
        set(value) = applyChange(SettingChange.LiveUpdates(value)) { it.copy(liveUpdates = value) }

    /** In class: Do Not Disturb while a class or exam is on (ClassMode); off by default. */
    var classMode: Boolean
        get() = state.value.classMode
        set(value) = applyChange(SettingChange.ClassMode(value)) { it.copy(classMode = value) }

    /** Assistant (Android 16+): the saved timetable and attendance for Android's app functions; off by default. */
    var assistant: Boolean
        get() = state.value.assistant
        set(value) = applyChange(SettingChange.Assistant(value)) { it.copy(assistant = value) }

    /** Calendar: classes, exams and the academic calendar in a calendar on the phone (app's CalendarSync); off by default. */
    var calendarSync: Boolean
        get() = state.value.calendarSync
        set(value) = applyChange(SettingChange.CalendarSync(value)) { it.copy(calendarSync = value) }

    /** The setup page after the first semester pick (app's Onboarding) was seen; shown once per install. */
    var onboarded: Boolean
        get() = state.value.onboarded
        set(value) = applyChange(SettingChange.Onboarded(value)) { it.copy(onboarded = value) }

    /** A semester was picked the first time, and the setup page that follows isn't done yet. */
    var onboardingPending: Boolean
        get() = state.value.onboardingPending
        set(value) = applyChange(SettingChange.OnboardingPending(value)) { it.copy(onboardingPending = value) }

    /**
     * The student (their username, as [AccountWatch] names them) whose things Kotlin keeps:
     * the rest of these settings, their photo and Gmail grant. Another one signing in lets go
     * of them; null signed out, or from before this was kept.
     */
    var student: String?
        get() = state.value.student
        set(value) = applyChange(SettingChange.Student(value)) { it.copy(student = value) }

    /** Semester ids whose Wrapped was opened. */
    var wrappedSeen: Set<String>
        get() = state.value.wrappedSeen.toSet()
        set(value) {
            val sorted = value.sorted()
            applyChange(SettingChange.WrappedSeen(sorted)) { it.copy(wrappedSeen = sorted) }
        }

    /** Semester ids whose Wrapped share images hide grades and marks. */
    var wrappedHideGrades: Set<String>
        get() = state.value.wrappedHideGrades.toSet()
        set(value) {
            val sorted = value.sorted()
            applyChange(SettingChange.WrappedHideGrades(sorted)) { it.copy(wrappedHideGrades = sorted) }
        }

    /** Wrapped share images leave out the first name. */
    var wrappedHideName: Boolean
        get() = state.value.wrappedHideName
        set(value) = applyChange(SettingChange.WrappedHideName(value)) { it.copy(wrappedHideName = value) }

    /** Wrapped share images leave out hostel times and outings. */
    var wrappedHideHostel: Boolean
        get() = state.value.wrappedHideHostel
        set(value) = applyChange(SettingChange.WrappedHideHostel(value)) { it.copy(wrappedHideHostel = value) }

    /** Hours between background syncs, one of Rust's `syncHourChoices()`. */
    var syncHours: Int
        get() = state.value.syncHours
        set(value) = applyChange(SettingChange.SyncHours(value)) { it.copy(syncHours = value) }

    /** Whether background sync notifies about changes of [kind]. */
    fun notifies(kind: ChangeKind): Boolean = kind !in state.value.notifyOff

    fun setNotifies(kind: ChangeKind, on: Boolean) = applyChange(SettingChange.Notifies(kind, on)) { current ->
        val next = if (on) current.notifyOff - kind else (current.notifyOff + kind).distinct()
        current.copy(notifyOff = next)
    }

    /** [key]'s value, in its unit. */
    fun tunable(key: TunableKey): Int = state.value.tunable(key)

    /** The whole snapshot, for Rust's settings rows. */
    val current: RustSettings get() = state.value

    /** Reads Rust's settings now, for a caller that needs a change Rust made itself before its push lands. */
    fun refresh() {
        store?.let { state.value = it.get() }
    }

    /** Applies [change] (a settings row's switch or number); nothing before the store opens. */
    fun set(change: SettingChange) {
        store?.let { state.value = it.set(change) }
    }

    /**
     * Opens Rust's [SettingsStore] synchronously and imports legacy SharedPreferences once if
     * `settings.json` does not exist yet. Safe from any thread; later calls do nothing.
     */
    @Synchronized
    fun load(context: Context) {
        if (store != null) return
        val app = context.applicationContext
        val s = SettingsStore.open(app.filesDir.path)
        if (s.needsImport()) {
            val p = app.getSharedPreferences("settings", Context.MODE_PRIVATE)
            val old = app.getSharedPreferences("sync", Context.MODE_PRIVATE)
            val map = buildMap<String, PrefValue> {
                p.all.forEach { (key, raw) -> toPrefValue(raw)?.let { put(key, it) } }
                if (old.contains("otp_misses")) {
                    put("settings_sync_otp_misses", PrefValue.Int(old.getInt("otp_misses", 0)))
                }
            }
            runCatching { s.import(map) }
                .onSuccess { imported ->
                    state.value = imported
                    // Clear only keys owned by Settings so other screens sharing "settings" prefs keep theirs.
                    val ownedKeys = settingsPrefKeys()
                    p.edit { ownedKeys.forEach(::remove) }
                    if (old.contains("otp_misses")) old.edit { remove("otp_misses") }
                }
                .onFailure { e ->
                    Log.warn("settings", "import failed: ${e::class.simpleName}")
                    state.value = s.get()
                }
        } else {
            state.value = s.get()
        }
        importLegacy(app, s)
        val main = Handler(Looper.getMainLooper())
        s.setListener(object : SettingsListener {
            override fun onSettings(settings: RustSettings) {
                if (Looper.myLooper() == Looper.getMainLooper()) {
                    state.value = settings
                } else {
                    main.post { state.value = settings }
                }
            }
        })
        // Set last: once [store] is visible, every value has been read.
        store = s
    }

    /** Values older versions kept in other SharedPreferences ([legacyPrefKeys]): to Rust once, then removed. */
    private fun importLegacy(app: Context, s: SettingsStore) {
        val found = legacyPrefKeys().mapNotNull { key ->
            val (file, name) = key.split('/', limit = 2)
            toPrefValue(app.getSharedPreferences(file, Context.MODE_PRIVATE).all[name])?.let { key to it }
        }.toMap()
        if (found.isEmpty()) return
        runCatching { s.importLegacy(found) }
            .onSuccess { imported ->
                state.value = imported
                found.keys.groupBy({ it.substringBefore('/') }, { it.substringAfter('/') }).forEach { (file, names) ->
                    app.getSharedPreferences(file, Context.MODE_PRIVATE).edit { names.forEach(::remove) }
                }
            }
            .onFailure { Log.warn("settings", "legacy import failed: ${it::class.simpleName}") }
    }

    /** Every value, for the state dump. */
    fun snapshot(): Map<String, Any?> =
        mapOf("calculatedInsights" to calculatedInsights, "showSkipAdvice" to showSkipAdvice, "themeMode" to themeMode.name.lowercase().replaceFirstChar { it.uppercase() }, "timetableView" to timetableView.name.lowercase().replaceFirstChar { it.uppercase() }, "colors" to colorChoice, "pureBlack" to pureBlack, "displaySize" to displaySize, "navTabs" to navTabs, "avatar" to (avatarPath != null)) +
            mapOf("backgroundSync" to backgroundSync, "liveUpdates" to liveUpdates, "classMode" to classMode, "assistant" to assistant, "calendarSync" to calendarSync, "syncHours" to syncHours, "syncPaused" to (SyncHealthState.pausedText != null), "notifyOff" to state.value.notifyOff.map { it.name.lowercase() }.sorted()) +
            mapOf("autoRefresh" to autoRefresh, "haptics" to haptics, "showBackgroundErrors" to showBackgroundErrors, "inspectTraffic" to inspectTraffic, "httpEngine" to httpEngine) + tunables().associate { it.prefKey to tunable(it.key) }
}

private fun toPrefValue(raw: Any?): PrefValue? = when (raw) {
    is Boolean -> PrefValue.Bool(raw)
    is Int -> PrefValue.Int(raw)
    is Long -> PrefValue.Long(raw)
    is Float -> PrefValue.Float(raw)
    is String -> PrefValue.Str(raw)
    is Set<*> -> PrefValue.StrSet(raw.filterIsInstance<String>())
    else -> null
}
