package vitapmate.features.settings

import vitapmate.ui.rememberHaptics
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.ZoomIn
import vitapmate.core.displaySizeChoices
import vitapmate.ui.ConnectedChoice
import com.composables.icons.lucide.Moon
import com.composables.icons.lucide.Smile
import com.composables.icons.lucide.Vibrate
import com.composables.icons.lucide.Palette as PaletteIcon
import com.composables.icons.lucide.PanelBottom
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.SunMoon
import com.composables.icons.lucide.Wallpaper
import com.composables.icons.lucide.WandSparkles
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.DesignPreset
import vitapmate.ui.system.LocalThemeRegistry
import vitapmate.ui.system.PreviewKind
import vitapmate.ui.system.ThemeEffects
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.graphics.shapes.Morph
import vitapmate.platform.Platform
import vitapmate.ui.AppTheme
import vitapmate.data.AppScope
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
import vitapmate.ui.ThemeBadge
import vitapmate.ui.appColorScheme
import vitapmate.ui.showToast
import vitapmate.ui.system.BadgeRole

@Composable
fun AppearanceGroup() {
    val nav = LocalNav.current
    val env = LocalSettingsEnv.current
    val caps = Platform.actions.capabilities
    val haptics = rememberHaptics()
    val s = Settings.current
    val registry = LocalThemeRegistry.current
    val activeConfig = AppTheme.design.config
    ListGroup(null) {
        GroupSegment(Modifier.testTag("settings.design_style.row")) {
            Label("Design style", Lucide.Sparkles)
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                registry.presets.forEach { preset ->
                    val selected = activeConfig.presetId == preset.id &&
                        activeConfig.surfaceId == preset.config.surfaceId &&
                        activeConfig.controlsId == preset.config.controlsId &&
                        activeConfig.navBarId == preset.config.navBarId
                    StylePresetCard(
                        preset = preset,
                        selected = selected,
                        onClick = {
                            haptics.tick()
                            val next = preset.config.copy(savedPresets = activeConfig.savedPresets)
                            val encoded = if (next == DesignConfig.Default) null else next.encode()
                            Settings.set(SettingChange.DesignConfig(encoded))
                            ThemeEffects.triggerForConfig(next, preset.previewAccent)
                            Log.info("ui.settings", "design_style ${preset.id}")
                        },
                    )
                }
            }
        }
        val activePresetLabel = registry.presets.firstOrNull { it.id == activeConfig.presetId }?.label
            ?: activeConfig.savedPresets.firstOrNull { it.id == activeConfig.presetId }?.name
            ?: "Custom"
        GroupItem(
            "Theme Studio",
            "settings.theme_studio",
            Lucide.WandSparkles,
            "$activePresetLabel · Mix surfaces, glass, pixel & atmospheres",
            onClick = { nav.push(Route.ThemeStudio) },
            trailing = { Chevron() },
        )
        GroupSegment(Modifier.testTag("settings.theme.row")) {
            Label("Theme", Lucide.SunMoon)
            val palette = Palette.entries.firstOrNull { it.name == s.colorChoice } ?: Palette.Default
            val wallpaper = s.colorChoice == Settings.WALLPAPER && caps.dynamicWallpaper
            val light = (if (wallpaper) rememberDynamicColorScheme(false) else null) ?: remember(palette) { appColorScheme(false, palette) }
            val dark = (if (wallpaper) rememberDynamicColorScheme(true) else null) ?: remember(palette, s.pureBlack) { appColorScheme(true, palette, s.pureBlack) }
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
                                    AppScope.launch {
                                        Settings.apply(SettingChange.ThemeMode(mode))
                                        env.refreshWidgets()
                                    }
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
        val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
        val setPureBlack: (Boolean) -> Unit = { next ->
            haptics.toggle(next)
            AppScope.launch {
                Settings.apply(SettingChange.PureBlack(next))
                env.refreshWidgets()
            }
        }
        GroupItem(
            "Pure black",
            "settings.pure_black",
            Lucide.Moon,
            if (dark) "Black backgrounds, for OLED screens" else "Only in dark theme",
            enabled = dark,
            onClick = { setPureBlack(!s.pureBlack) },
            trailing = { ItemSwitch(s.pureBlack, setPureBlack, enabled = dark) },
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
            val choices = remember { displaySizeChoices() }
            ConnectedChoice(
                choices,
                choices.firstOrNull { it.percent == s.displaySize } ?: choices.first(),
                onSelect = { choice ->
                    Settings.set(SettingChange.DisplaySize(choice.percent))
                    Log.info("ui.settings", "display size ${choice.percent}")
                },
                tag = "settings.display_size",
                key = { "${it.percent}" },
                label = { it.label },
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
                if (caps.dynamicWallpaper) {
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
        if (caps.appIconChange) {
            GroupSegment {
                Label("App icon", Lucide.Smile)
                val scope = rememberCoroutineScope()
                val loadedIcon = rememberCurrentAppIcon()
                var icon by remember(loadedIcon) { mutableStateOf(loadedIcon) }
                val applyIcon = rememberAppIconApplier(env.splashStyle)
                Row(
                    Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    appIconChoices().forEach { i ->
                        Swatch(i.name, "settings.icon.${i.name.lowercase()}", i == icon, ring = RoundedCornerShape(21.dp), onClick = {
                            if (i != icon) {
                                icon = i
                                scope.launch { applyIcon(i) }
                                haptics.tick()
                                Log.info("ui.settings", "icon ${i.name.lowercase()}")
                                showToast("App icon changed", "Your home screen may take a moment to show it.")
                            }
                        }) {
                            // The adaptive icon's layers: the foreground's middle two thirds fill the squircle.
                            val squircle = RoundedCornerShape(17.dp)
                            Box(Modifier.size(48.dp).clip(squircle).background(i.background).border(1.dp, MaterialTheme.colorScheme.outlineVariant, squircle), Alignment.Center) {
                                AppIconForeground(i.lightHead, env.launcherForeground, env.launcherForegroundLight)
                            }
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

@Composable
private fun Label(text: String, icon: ImageVector) = Row(
    Modifier.padding(bottom = 12.dp),
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    ThemeBadge(BadgeRole.Icon, MaterialTheme.colorScheme.secondaryContainer, Modifier.size(40.dp)) {
        Icon(icon, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSecondaryContainer)
    }
    Text(text, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurface)
}

@Composable
private fun PaletteDot(primary: Color, surface: Color, accent: Color, shape: Shape) = Box(Modifier.size(48.dp).clip(shape).background(surface)) {
    Box(Modifier.fillMaxWidth().size(24.dp).background(primary))
    Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 7.dp).size(10.dp).background(accent, CircleShape))
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
private val cookieMorph by lazy { Morph(MaterialShapes.Circle, MaterialShapes.Cookie12Sided) }

private class MorphShape(private val morph: Morph, private val progress: Float) : Shape {
    override fun createOutline(size: Size, layoutDirection: LayoutDirection, density: Density): Outline {
        val path = morph.toComposePath(progress)
        path.transform(Matrix().apply { scale(size.width, size.height) })
        return Outline.Generic(path)
    }
}

private fun Morph.toComposePath(progress: Float, path: Path = Path()): Path {
    path.rewind()
    var first = true
    forEachCubic(progress) { cubic ->
        if (first) {
            path.moveTo(cubic.anchor0X, cubic.anchor0Y)
            first = false
        }
        path.cubicTo(
            cubic.control0X,
            cubic.control0Y,
            cubic.control1X,
            cubic.control1Y,
            cubic.anchor1X,
            cubic.anchor1Y,
        )
    }
    if (!first) path.close()
    return path
}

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

@Composable
private fun Check(modifier: Modifier = Modifier) = Box(
    modifier.size(20.dp).background(MaterialTheme.colorScheme.primary, CircleShape).border(2.dp, AppTheme.colors.card, CircleShape),
    Alignment.Center,
) { Icon(Lucide.Check, null, Modifier.size(12.dp), tint = MaterialTheme.colorScheme.onPrimary) }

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

@Composable
internal fun StylePresetCard(
    preset: DesignPreset,
    selected: Boolean,
    onClick: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val cardShape = AppTheme.shapes.inset
    Box {
        Column(
            Modifier
                .width(116.dp)
                .clip(cardShape)
                .background(scheme.surfaceContainerHigh)
                .border(2.dp, if (selected) scheme.primary else scheme.outlineVariant.copy(alpha = 0.45f), cardShape)
                .selectable(selected, role = Role.RadioButton, onClick = onClick)
                .testTag("settings.style.${preset.id}")
                .padding(8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Canvas(Modifier.fillMaxWidth().height(54.dp).clip(AppTheme.shapes.small)) {
                drawRect(preset.previewSurface)
                val pad = 7.dp.toPx()
                when (preset.previewKind) {
                    PreviewKind.Glass -> {
                        drawCircle(preset.previewPrimary.copy(alpha = 0.45f), size.minDimension * 0.6f, Offset(size.width * 0.25f, size.height * 0.75f))
                        drawCircle(preset.previewAccent.copy(alpha = 0.42f), size.minDimension * 0.5f, Offset(size.width * 0.82f, size.height * 0.25f))
                        val pillH = 20.dp.toPx()
                        val top = size.height - pillH - pad
                        drawRoundRect(Color.White.copy(alpha = 0.45f), Offset(pad, top), Size(size.width - pad * 2, pillH), CornerRadius(pillH / 2))
                        drawRoundRect(Color.White.copy(alpha = 0.85f), Offset(pad, top), Size(size.width - pad * 2, pillH), CornerRadius(pillH / 2), style = androidx.compose.ui.graphics.drawscope.Stroke(1.2.dp.toPx()))
                    }
                    PreviewKind.Pixel -> {
                        val s = 3.dp.toPx()
                        drawRect(Color(0xFF1B1B26), Offset(pad + s, pad + s), Size(size.width - pad * 2 - s, 18.dp.toPx()))
                        drawRect(preset.previewPrimary, Offset(pad, pad), Size(size.width - pad * 2 - s, 18.dp.toPx()))
                        drawRect(Color(0xFF1B1B26), Offset(pad + s, size.height - 15.dp.toPx() + s), Size((size.width - pad * 2) * 0.65f, 10.dp.toPx()))
                        drawRect(preset.previewAccent, Offset(pad, size.height - 15.dp.toPx()), Size((size.width - pad * 2) * 0.65f, 10.dp.toPx()))
                    }
                    PreviewKind.Festive -> {
                        drawRoundRect(preset.previewPrimary, Offset(pad, pad), Size(size.width - pad * 2, 16.dp.toPx()), CornerRadius(6.dp.toPx()))
                        drawRoundRect(preset.previewAccent, Offset(pad, size.height - 18.dp.toPx()), Size((size.width - pad * 2) * 0.7f, 11.dp.toPx()), CornerRadius(5.dp.toPx()))
                        // Snowflakes
                        listOf(0.2f to 0.22f, 0.55f to 0.35f, 0.82f to 0.18f, 0.72f to 0.72f, 0.35f to 0.68f).forEach { (fx, fy) ->
                            drawCircle(Color.White.copy(alpha = 0.9f), 2.dp.toPx(), Offset(size.width * fx, size.height * fy))
                        }
                    }
                    else -> {
                        val bar = 9.dp.toPx()
                        drawRoundRect(preset.previewPrimary, Offset(pad, pad), Size((size.width - pad * 2) * 0.6f, bar), CornerRadius(bar / 2))
                        drawRoundRect(preset.previewAccent.copy(alpha = 0.28f), Offset(pad, pad + bar + 5.dp.toPx()), Size(size.width - pad * 2, bar), CornerRadius(bar / 2))
                        drawRoundRect(preset.previewPrimary.copy(alpha = 0.18f), Offset(pad, pad + (bar + 5.dp.toPx()) * 2), Size((size.width - pad * 2) * 0.8f, bar), CornerRadius(bar / 2))
                    }
                }
            }
            Text(
                preset.label,
                Modifier.padding(top = 6.dp),
                style = MaterialTheme.typography.labelMedium,
                color = if (selected) scheme.onSurface else scheme.onSurfaceVariant,
                maxLines = 1,
            )
            preset.badge?.let { badge ->
                Text(
                    badge,
                    style = MaterialTheme.typography.labelSmall,
                    color = scheme.primary,
                    maxLines = 1,
                )
            }
        }
        if (selected) Check(Modifier.align(Alignment.TopEnd).offset(4.dp, (-4).dp))
    }
}
