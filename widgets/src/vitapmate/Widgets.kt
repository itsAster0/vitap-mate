package vitapmate

import android.appwidget.AppWidgetProviderInfo
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import androidx.collection.intSetOf
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.*
import androidx.glance.ColorFilter
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalContext
import androidx.glance.LocalSize
import androidx.glance.action.Action
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn
import androidx.glance.appwidget.lazy.LazyListScope
import androidx.glance.appwidget.updateAll
import androidx.glance.background
import androidx.glance.color.ColorProvider as dayNightColorProvider
import androidx.glance.color.ColorProviders
import androidx.glance.color.DynamicThemeColorProviders
import androidx.glance.color.colorProviders
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.RowScope
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import java.util.concurrent.ConcurrentHashMap
import kotlin.reflect.KClass
import vitapmate.core.Core
import vitapmate.core.ThemeMode
import vitapmate.data.AppCore
import vitapmate.data.AppStore
import vitapmate.data.Settings
import vitapmate.data.attempt
import vitapmate.data.offMain
import vitapmate.data.coreFlow
import vitapmate.observability.Log

object Widgets {
    const val OPEN_EXTRA = "open"

    const val TALL_DP = 120

    const val BADGE_DP = 170

    /** Set once the pickers' previews are published; renamed when a widget's look changes, so they publish again. */
    private const val PREVIEW_SET = "preview_set_widgets"

    private val receivers: List<Pair<GlanceAppWidget, KClass<out GlanceAppWidgetReceiver>>> = listOf(
        TimetableWidget to TimetableWidgetReceiver::class,
        AttendanceWidget to AttendanceWidgetReceiver::class,
        ExamsWidget to ExamsWidgetReceiver::class,
        MessWidget to MessWidgetReceiver::class,
    )

    suspend fun refresh(context: Context) {
        offMain("widget", "refresh") { draw(context) }
    }

    private suspend fun draw(context: Context) {
        // One broken widget leaves the others drawn.
        receivers.forEach { offMain("widget", "update ${it.first::class.simpleName}") { it.first.updateAll(context) } }
        val prefs = context.getSharedPreferences("widget", Context.MODE_PRIVATE)
        if (Build.VERSION.SDK_INT < 35 || prefs.getBoolean(PREVIEW_SET, false)) return
        val manager = GlanceAppWidgetManager(context)
        val categories = intSetOf(AppWidgetProviderInfo.WIDGET_CATEGORY_HOME_SCREEN, AppWidgetProviderInfo.WIDGET_CATEGORY_KEYGUARD)
        if (receivers.all { manager.setWidgetPreviews(it.second, categories) == GlanceAppWidgetManager.SET_WIDGET_PREVIEWS_RESULT_SUCCESS }) {
            prefs.edit().putBoolean(PREVIEW_SET, true).apply()
        }
    }

    /** Loads persisted settings before reading them during cold widget updates or previews. */
    suspend fun loadSettings(context: Context) {
        attempt { Settings.ensureLoaded(context.applicationContext) }
            .onFailure { Log.warn("widget", "settings unavailable: ${it::class.simpleName}") }
    }

    suspend fun <T> cached(context: Context, name: String, block: suspend (Core, String) -> T): T? {
        Settings.load(context.applicationContext)
        AppCore.start(context)
        return attempt { coreFlow("widget.$name", block) }
            .onFailure { Log.warn("widget", "$name unavailable: ${it::class.simpleName}") }.getOrNull()
    }
}

/** Subtle elevated surface for rows/cards on a pure-black OLED widget background. */
internal val PureBlackSurfaceVariant = Color(0xFF141414)

@Composable
fun WidgetTheme(
    // Read AppStore.flow directly so updates right after Settings.ensureLoaded/apply never see a stale Main post.
    themeMode: ThemeMode = AppStore.flow.value.settings.themeMode,
    pureBlack: Boolean = AppStore.flow.value.settings.pureBlack,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val colors = remember(context, themeMode, pureBlack) { widgetColors(context, themeMode, pureBlack) }
    GlanceTheme(colors = colors, content = content)
}

internal fun widgetColors(context: Context, themeMode: ThemeMode, pureBlack: Boolean): ColorProviders {
    if (themeMode == ThemeMode.SYSTEM && !pureBlack) return DynamicThemeColorProviders
    val lightCtx by lazy { context.withNightMode(night = false) }
    val darkCtx by lazy { context.withNightMode(night = true) }
    return resolveWidgetColors(
        base = DynamicThemeColorProviders,
        themeMode = themeMode,
        pureBlack = pureBlack,
        dayOf = { it.getColor(lightCtx) },
        nightOf = { it.getColor(darkCtx) },
    )
}

internal fun resolveWidgetColors(
    base: ColorProviders,
    themeMode: ThemeMode,
    pureBlack: Boolean,
    dayOf: (ColorProvider) -> Color,
    nightOf: (ColorProvider) -> Color,
): ColorProviders {
    if (themeMode == ThemeMode.SYSTEM && !pureBlack) return base

    fun pick(provider: ColorProvider): ColorProvider = when (themeMode) {
        ThemeMode.SYSTEM -> provider
        ThemeMode.LIGHT -> ColorProvider(dayOf(provider))
        ThemeMode.DARK -> ColorProvider(nightOf(provider))
    }

    fun surface(provider: ColorProvider, blackColor: Color): ColorProvider = when (themeMode) {
        // Override night only so system light mode keeps its dynamic light surface.
        ThemeMode.SYSTEM -> dayNightColorProvider(day = dayOf(provider), night = blackColor)
        ThemeMode.LIGHT -> ColorProvider(dayOf(provider))
        ThemeMode.DARK -> ColorProvider(if (pureBlack) blackColor else nightOf(provider))
    }

    return colorProviders(
        primary = pick(base.primary),
        onPrimary = pick(base.onPrimary),
        primaryContainer = pick(base.primaryContainer),
        onPrimaryContainer = pick(base.onPrimaryContainer),
        secondary = pick(base.secondary),
        onSecondary = pick(base.onSecondary),
        secondaryContainer = pick(base.secondaryContainer),
        onSecondaryContainer = pick(base.onSecondaryContainer),
        tertiary = pick(base.tertiary),
        onTertiary = pick(base.onTertiary),
        tertiaryContainer = pick(base.tertiaryContainer),
        onTertiaryContainer = pick(base.onTertiaryContainer),
        error = pick(base.error),
        errorContainer = pick(base.errorContainer),
        onError = pick(base.onError),
        onErrorContainer = pick(base.onErrorContainer),
        background = surface(base.background, Color.Black),
        onBackground = surface(base.onBackground, Color.White),
        surface = surface(base.surface, Color.Black),
        onSurface = surface(base.onSurface, Color.White),
        surfaceVariant = surface(base.surfaceVariant, PureBlackSurfaceVariant),
        onSurfaceVariant = pick(base.onSurfaceVariant),
        outline = pick(base.outline),
        inverseOnSurface = pick(base.inverseOnSurface),
        inverseSurface = pick(base.inverseSurface),
        inversePrimary = pick(base.inversePrimary),
        widgetBackground = surface(base.widgetBackground, Color.Black),
    )
}

private fun Context.withNightMode(night: Boolean): Context {
    val flag = if (night) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
    val config = Configuration(resources.configuration).apply {
        uiMode = (uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or flag
    }
    return createConfigurationContext(config)
}

@Composable
fun widgetOpenAction(open: String): Action {
    val context = LocalContext.current
    val intent = Intent().setClassName(context, "vitapmate.MainActivity").putExtra(Widgets.OPEN_EXTRA, open)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
    return actionStartActivity(intent)
}

@Composable
fun widgetRoot(open: String, openAction: Action = widgetOpenAction(open)): GlanceModifier =
    GlanceModifier.fillMaxSize().appWidgetBackground().cornerRadius(android.R.dimen.system_app_widget_background_radius)
        .clickable(openAction)

@Composable
fun widgetBadge() = LocalSize.current.width >= Widgets.BADGE_DP.dp

@Composable
fun widgetTall() = LocalSize.current.height >= Widgets.TALL_DP.dp

/** Resolves a `widget_*` drawable in the host app's resources by name (kept in `app/res/raw/keep.xml`). */
private val drawableCache = ConcurrentHashMap<String, Int>()

@Composable
internal fun widgetDrawable(name: String): Int {
    val context = LocalContext.current
    return drawableCache.getOrPut(name) {
        @Suppress("DiscouragedApi")
        context.resources.getIdentifier(name, "drawable", context.packageName)
    }
}

@Composable
fun WidgetMessage(open: String, icon: String, text: String) {
    val c = GlanceTheme.colors
    val badge = widgetBadge()
    Row(widgetRoot(open).background(c.widgetBackground).padding(start = if (badge) 8.dp else 14.dp, end = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        if (badge) Cookie(c.primaryContainer) {
            Image(ImageProvider(widgetDrawable(icon)), null, GlanceModifier.size(22.dp), colorFilter = ColorFilter.tint(c.onPrimaryContainer))
        }
        Text(text, style = TextStyle(c.onSurface, 14.5.sp, FontWeight.Medium), maxLines = 2)
    }
}

@Composable
fun blockColors(danger: Boolean) = GlanceTheme.colors.let { if (danger) it.error to it.onError else it.primary to it.onPrimary }

@Composable
fun WidgetShort(open: String, label: String, name: String, badge: @Composable () -> Unit, danger: Boolean = false, chips: @Composable () -> Unit = {}) {
    val (fill, ink) = blockColors(danger)
    val wide = widgetBadge()
    Row(widgetRoot(open).background(fill).padding(start = if (wide) 8.dp else 14.dp, end = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        if (wide) Cookie(ink) { badge() }
        Column {
            Text(label, style = TextStyle(ink, 12.sp, FontWeight.Medium), maxLines = 1)
            Text(name, style = TextStyle(ink, 16.5.sp, FontWeight.Bold), maxLines = 1)
            chips()
        }
    }
}

@Composable
fun BadgeText(big: String, small: String?, danger: Boolean = false) {
    val ink = blockColors(danger).first
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(big, style = TextStyle(ink, 14.sp, FontWeight.Bold), maxLines = 1)
        if (small != null) Text(small, style = TextStyle(ink, 9.5.sp, FontWeight.Medium), maxLines = 1)
    }
}

@Composable
fun WidgetTall(
    open: String,
    pill: String,
    range: String,
    name: String,
    chips: @Composable () -> Unit,
    heading: String,
    danger: Boolean = false,
    rows: LazyListScope.(openAction: Action) -> Unit,
) {
    val c = GlanceTheme.colors
    val (fill, ink) = blockColors(danger)
    val openAction = widgetOpenAction(open)
    // LazyColumn backs an Android ListView so tall widgets scroll when content exceeds the widget bounds.
    Box(widgetRoot(open, openAction).background(c.widgetBackground).padding(8.dp)) {
        LazyColumn(GlanceModifier.fillMaxSize()) {
            item {
                Column(GlanceModifier.fillMaxWidth().cornerRadius(22.dp).background(fill).clickable(openAction).padding(horizontal = 14.dp, vertical = 12.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(pill, GlanceModifier.cornerRadius(12.dp).background(ink).padding(horizontal = 9.dp, vertical = 3.dp), TextStyle(fill, 11.5.sp, FontWeight.Bold), maxLines = 1)
                        Text(range, GlanceModifier.padding(start = 8.dp), TextStyle(ink, 12.5.sp, FontWeight.Medium), maxLines = 1)
                    }
                    Text(name, GlanceModifier.padding(top = 3.dp), TextStyle(ink, 20.sp, FontWeight.Bold), maxLines = 1)
                    chips()
                }
            }
            if (heading.isNotEmpty()) {
                item {
                    Text(
                        heading,
                        GlanceModifier.fillMaxWidth().clickable(openAction).padding(start = 10.dp, end = 10.dp, top = 9.dp, bottom = 5.dp),
                        TextStyle(c.onSurfaceVariant, 12.5.sp, FontWeight.Medium),
                    )
                }
            }
            rows(openAction)
        }
    }
}

@Composable
fun WidgetRow(i: Int, count: Int, edge: Boolean, onClick: Action, content: @Composable RowScope.() -> Unit) {
    val c = GlanceTheme.colors
    val shape = widgetDrawable(
        when {
            count == 1 -> "widget_row_single"
            i == 0 -> "widget_row_first"
            i == count - 1 -> "widget_row_last"
            else -> "widget_row_mid"
        },
    )
    fun tinted(color: ColorProvider) = GlanceModifier.background(ImageProvider(shape), colorFilter = ColorFilter.tint(color))
    Box(GlanceModifier.fillMaxWidth().height(if (i == 0) 31.dp else 33.dp).padding(top = if (i == 0) 0.dp else 2.dp)) {
        Row((if (edge) tinted(c.primary).padding(start = 3.dp) else GlanceModifier).fillMaxSize().clickable(onClick)) {
            Row(tinted(c.surfaceVariant).fillMaxSize().padding(start = if (edge) 9.dp else 12.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically, content = content)
        }
    }
}

@Composable
fun Cookie(fill: ColorProvider, content: @Composable () -> Unit) {
    Box(
        GlanceModifier.size(54.dp).background(ImageProvider(widgetDrawable("widget_cookie")), colorFilter = ColorFilter.tint(fill)),
        contentAlignment = Alignment.Center,
    ) { content() }
    Spacer(GlanceModifier.width(10.dp))
}

@Composable
fun Chips(place: String, rest: List<String>, size: TextUnit) {
    if (place.isEmpty() && rest.isEmpty()) return
    val c = GlanceTheme.colors
    val chip = GlanceModifier.cornerRadius(10.dp).background(c.primaryContainer).padding(horizontal = 7.dp, vertical = 2.dp)
    val style = TextStyle(c.onPrimaryContainer, size, FontWeight.Medium)
    Row(GlanceModifier.padding(top = 5.dp), verticalAlignment = Alignment.CenterVertically) {
        if (place.isNotEmpty()) {
            Row(chip, verticalAlignment = Alignment.CenterVertically) {
                Image(ImageProvider(widgetDrawable("widget_pin")), null, GlanceModifier.size(12.dp), colorFilter = ColorFilter.tint(c.onPrimaryContainer))
                Text(place, GlanceModifier.padding(start = 4.dp), style, maxLines = 1)
            }
        }
        rest.forEachIndexed { i, text ->
            if (i > 0 || place.isNotEmpty()) Spacer(GlanceModifier.width(5.dp))
            Text(text, chip, style, maxLines = 1)
        }
    }
}
