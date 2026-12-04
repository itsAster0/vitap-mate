package vitapmate.features.settings

import vitapmate.ui.rememberHaptics
import android.os.Build
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.*
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.ZoomIn
import vitapmate.core.displaySizes
import vitapmate.ui.ConnectedChoice
import com.composables.icons.lucide.Moon
import com.composables.icons.lucide.Smile
import com.composables.icons.lucide.Vibrate
import com.composables.icons.lucide.Palette as PaletteIcon
import com.composables.icons.lucide.PanelBottom
import com.composables.icons.lucide.SunMoon
import com.composables.icons.lucide.Wallpaper
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.graphics.shapes.Morph
import androidx.graphics.shapes.toPath
import vitapmate.ui.AppTheme
import vitapmate.data.Settings
import kotlinx.coroutines.launch
import vitapmate.core.SettingChange
import vitapmate.core.ThemeMode
import vitapmate.observability.Log
import vitapmate.ui.Chevron
import vitapmate.ui.Corners
import vitapmate.ui.GroupItem
import vitapmate.ui.GroupSegment
import vitapmate.ui.ItemSwitch
import vitapmate.ui.ListGroup
import vitapmate.ui.LocalNav
import vitapmate.ui.Palette
import vitapmate.ui.Route
import vitapmate.ui.appColorScheme
import vitapmate.ui.showToast

/** Settings → Appearance: light/dark, the colours (wallpaper or a palette), the app icon ([AppIcon]) and the nav bar's tabs. */
@Composable
fun AppearanceGroup() {
    val nav = LocalNav.current
    val env = LocalSettingsEnv.current
    val haptics = rememberHaptics()
    val s = Settings.current
    // The page's title names it.
    ListGroup(null) {
        GroupSegment(Modifier.testTag("settings.theme.row")) {
            Label("Theme", Lucide.SunMoon)
            val context = LocalContext.current
            val palette = Palette.entries.firstOrNull { it.name == s.colorChoice } ?: Palette.Default
            val wallpaper = s.colorChoice == Settings.WALLPAPER && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
            val light = if (wallpaper) dynamicLightColorScheme(context) else remember(palette) { appColorScheme(false, palette) }
            val dark = if (wallpaper) dynamicDarkColorScheme(context) else remember(palette, s.pureBlack) { appColorScheme(true, palette, s.pureBlack) }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                ThemeMode.entries.forEach { mode ->
                    val selected = mode == s.themeMode
                    val label = mode.name.lowercase().replaceFirstChar { it.uppercase() }
                    val scheme = MaterialTheme.colorScheme
                    Box(Modifier.weight(1f)) {
                        Column(
                            Modifier.fillMaxWidth().clip(Corners.inset).background(scheme.surfaceContainerHigh)
                                .border(2.dp, if (selected) scheme.primary else Color.Transparent, Corners.inset)
                                .selectable(selected, role = Role.RadioButton) {
                                    haptics.tick()
                                    Settings.set(SettingChange.ThemeMode(mode))
                                    Log.info("ui.settings", "theme ${mode.name.lowercase()}")
                                }
                                .semantics { contentDescription = if (mode == ThemeMode.SYSTEM) "Follow the system" else label }
                                .testTag("settings.theme.${mode.name.lowercase()}")
                                .padding(start = 8.dp, top = 8.dp, end = 8.dp, bottom = 9.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            ThemePreview(
                                when (mode) {
                                    ThemeMode.SYSTEM -> listOf(light, dark)
                                    ThemeMode.LIGHT -> listOf(light)
                                    ThemeMode.DARK -> listOf(dark)
                                },
                            )
                            Text(
                                label,
                                Modifier.padding(top = 7.dp).clearAndSetSemantics {},
                                style = MaterialTheme.typography.labelMedium,
                                color = if (selected) scheme.onSurface else scheme.onSurfaceVariant,
                            )
                        }
                        if (selected) Check(Modifier.align(Alignment.TopEnd).offset(5.dp, (-5).dp))
                    }
                }
            }
        }
        // Only matters while the app is dark (Dark, or System with the system dark).
        val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
        GroupItem(
            "Pure black",
            "settings.pure_black",
            Lucide.Moon,
            if (dark) "Black backgrounds, for OLED screens" else "Only in dark theme",
            enabled = dark,
            onClick = { val next = !s.pureBlack; Settings.set(SettingChange.PureBlack(next)); haptics.toggle(next) },
            trailing = { ItemSwitch(s.pureBlack, { Settings.set(SettingChange.PureBlack(it)); haptics.toggle(it) }, enabled = dark) },
            on = s.pureBlack,
        )
        GroupItem(
            "Haptics",
            "settings.haptics",
            Lucide.Vibrate,
            onClick = { val next = !s.haptics; Settings.set(SettingChange.Haptics(next)); haptics.toggle(next) },
            trailing = { ItemSwitch(s.haptics, { Settings.set(SettingChange.Haptics(it)); haptics.toggle(it) }) },
            on = s.haptics,
        )
        GroupSegment(Modifier.testTag("settings.display_size.row")) {
            Label("Display size", Lucide.ZoomIn)
            ConnectedChoice(
                displaySizes().toList(),
                s.displaySize,
                onSelect = { size ->
                    Settings.set(SettingChange.DisplaySize(size))
                    Log.info("ui.settings", "display size $size")
                },
                tag = "settings.display_size",
                key = { "$it" },
                label = { when (it) { 0 -> "System"; 90 -> "Small"; 100 -> "Medium"; else -> "Large" } },
            )
        }
        GroupSegment {
            Label("Colours", Lucide.PaletteIcon)
            val choice = s.colorChoice
            val wallpaper = choice == Settings.WALLPAPER
            val selected = if (wallpaper) null else Palette.entries.firstOrNull { it.name == choice } ?: Palette.Default
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    Swatch("Wallpaper", "settings.colors.wallpaper", wallpaper, { pick(Settings.WALLPAPER) }) {
                        Box(Modifier.size(48.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape), Alignment.Center) {
                            Icon(Lucide.Wallpaper, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onPrimaryContainer)
                        }
                    }
                }
                Palette.entries.forEach { p ->
                    Swatch(p.label, "settings.colors.${p.name.lowercase()}", p == selected, { pick(p.name) }, ring = null) {
                        val scheme = remember(p, dark) { appColorScheme(dark, p) }
                        val cookie by animateFloatAsState(if (p == selected) 1f else 0f, MaterialTheme.motionScheme.defaultSpatialSpec())
                        PaletteDot(scheme.primary, scheme.surfaceContainerHigh, p.accent, remember(cookie) { MorphShape(cookieMorph, cookie) })
                    }
                }
            }
        }
        GroupSegment {
            Label("App icon", Lucide.Smile)
            val context = LocalContext.current
            val scope = rememberCoroutineScope()
            var icon by remember { mutableStateOf<AppIcon?>(null) }
            LaunchedEffect(Unit) { icon = AppIcon.current(context) }
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                AppIcon.entries.forEach { i ->
                    Swatch(i.name, "settings.icon.${i.name.lowercase()}", i == icon, ring = RoundedCornerShape(21.dp), onClick = {
                        if (i != icon) {
                            icon = i
                            scope.launch { AppIcon.set(context, i, env.splashStyle) }
                            haptics.tick()
                            Log.info("ui.settings", "icon ${i.name.lowercase()}")
                            showToast("App icon changed", "Your home screen may take a moment to show it.")
                        }
                    }) {
                        // The adaptive icon's layers: the foreground's middle two thirds fill the squircle.
                        val squircle = RoundedCornerShape(17.dp)
                        Box(Modifier.size(48.dp).clip(squircle).background(i.background).border(1.dp, MaterialTheme.colorScheme.outlineVariant, squircle), Alignment.Center) {
                            Image(
                                painterResource(if (i.lightHead) env.launcherForegroundLight else env.launcherForeground),
                                null,
                                Modifier.requiredSize(72.dp),
                            )
                        }
                    }
                }
            }
        }
        GroupItem(
            "Tabs in the bar",
            "settings.tabs",
            Lucide.PanelBottom,
            env.navTabs().mapNotNull { env.featureById(it)?.label }.joinToString(", "),
            onClick = { nav.push(Route.Tabs) },
            trailing = { Chevron() },
            below = { BarPreview(Modifier.padding(top = 7.dp)) },
        )
    }
}

private fun pick(choice: String) {
    Settings.set(SettingChange.ColorChoice(choice))
    Log.info("ui.settings", "colors $choice")
}

/** A segment's heading: an icon in a tonal circle and [text], like a [GroupItem]'s. */
@Composable
private fun Label(text: String, icon: ImageVector) = Row(
    Modifier.padding(bottom = 12.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Box(Modifier.size(40.dp).background(MaterialTheme.colorScheme.secondaryContainer, CircleShape), Alignment.Center) {
        Icon(icon, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSecondaryContainer)
    }
    Text(text, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurface)
}

/** A palette in [shape]: its primary on top, a surface below with its accent as a dot. */
@Composable
private fun PaletteDot(primary: Color, surface: Color, accent: Color, shape: Shape) = Box(Modifier.size(48.dp).clip(shape).background(surface)) {
    Box(Modifier.fillMaxWidth().size(24.dp).background(primary))
    Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 7.dp).size(10.dp).background(accent, CircleShape))
}

/** The chosen palette's circle turns into a cookie. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
private val cookieMorph by lazy { Morph(MaterialShapes.Circle, MaterialShapes.Cookie12Sided) }

/** [morph] at [progress], scaled to the size (Material's shapes are in a unit square). */
private class MorphShape(private val morph: Morph, private val progress: Float) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val path = morph.toPath(progress).asComposePath()
        path.transform(Matrix().apply { scale(size.width, size.height) })
        return Outline.Generic(path)
    }
}

/** A theme as a tiny screen: its background with three bars (the first in its primary); two schemes split diagonally. */
@Composable
private fun ThemePreview(schemes: List<ColorScheme>) = Canvas(Modifier.fillMaxWidth().height(54.dp).clip(RoundedCornerShape(11.dp))) {
    val pad = 8.dp.toPx()
    val bar = 8.dp.toPx()
    val draw = { scheme: ColorScheme ->
        drawRect(scheme.background)
        repeat(3) { r ->
            val width = (size.width - pad * 2) * if (r == 0) 0.55f else 1f
            drawRoundRect(if (r == 0) scheme.primary else scheme.surfaceContainerHigh, Offset(pad, pad + r * (bar + 4.dp.toPx())), Size(width, bar), CornerRadius(bar / 2))
        }
    }
    schemes.forEachIndexed { i, scheme ->
        if (i == 0) draw(scheme)
        else clipPath(Path().apply { moveTo(size.width * 0.62f, 0f); lineTo(size.width, 0f); lineTo(size.width, size.height); lineTo(size.width * 0.38f, size.height); close() }) { draw(scheme) }
    }
}

/** The chosen mark: a check in a primary circle ringed with the card colour. */
@Composable
private fun Check(modifier: Modifier = Modifier) = Box(
    modifier.size(20.dp).background(MaterialTheme.colorScheme.primary, CircleShape).border(2.dp, AppTheme.colors.card, CircleShape),
    Alignment.Center,
) { Icon(Lucide.Check, null, Modifier.size(12.dp), tint = MaterialTheme.colorScheme.onPrimary) }

/** One colour choice: [preview], a [ring] (if any) and check when [selected], the [label] under it. */
@Composable
private fun Swatch(label: String, tag: String, selected: Boolean, onClick: () -> Unit, ring: Shape? = CircleShape, preview: @Composable () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Column(
        Modifier.clip(MaterialTheme.shapes.medium).selectable(selected, role = Role.RadioButton, onClick = onClick).padding(4.dp).testTag(tag),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.border(2.dp, if (selected && ring != null) scheme.primary else Color.Transparent, ring ?: CircleShape).padding(4.dp), Alignment.Center) {
            preview()
            if (selected) Check(Modifier.align(Alignment.TopEnd))
        }
        Text(label, Modifier.padding(top = 4.dp), style = MaterialTheme.typography.labelMedium, color = if (selected) scheme.onSurface else scheme.onSurfaceVariant)
    }
}
