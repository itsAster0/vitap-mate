package vitapmate.features.settings

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.BookmarkPlus
import com.composables.icons.lucide.Calendar
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Download
import com.composables.icons.lucide.GraduationCap
import com.composables.icons.lucide.LayoutGrid
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.RotateCcw
import com.composables.icons.lucide.Sparkles
import com.composables.icons.lucide.Trash2
import com.composables.icons.lucide.WandSparkles
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import vitapmate.core.SettingChange
import vitapmate.data.Settings
import vitapmate.observability.Log
import vitapmate.ui.ActionButton
import vitapmate.ui.AppDialog
import vitapmate.ui.AppSlider
import vitapmate.ui.AppSwitch
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ButtonVariant
import vitapmate.ui.ChoiceChip
import vitapmate.ui.Feature
import vitapmate.ui.FloatingNavBar
import vitapmate.ui.GroupSegment
import vitapmate.ui.IconAction
import vitapmate.ui.ListGroup
import vitapmate.ui.Page
import vitapmate.ui.ProgressBar
import vitapmate.ui.SectionCard
import vitapmate.ui.SlideToConfirm
import vitapmate.ui.Space
import vitapmate.ui.StatTile
import vitapmate.ui.StatusChip
import vitapmate.ui.ToastTone
import vitapmate.ui.ToneBadge
import vitapmate.ui.rememberHaptics
import vitapmate.ui.showToast
import vitapmate.ui.system.ATMOSPHERE_NONE
import vitapmate.ui.system.ActionPhase
import vitapmate.ui.system.BackdropHost
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.FONT_MONO
import vitapmate.ui.system.FONT_SANS
import vitapmate.ui.system.FONT_SERIF
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.system.LocalThemeRegistry
import vitapmate.ui.system.MOTION_EXPRESSIVE
import vitapmate.ui.system.MOTION_FLUID
import vitapmate.ui.system.MOTION_GENTLE
import vitapmate.ui.system.MOTION_REDUCED
import vitapmate.ui.system.MOTION_SNAPPY
import vitapmate.ui.system.SavedPreset
import vitapmate.ui.system.ThemeEffects
import kotlin.math.roundToInt

private val seedSwatches = listOf(
    0xFF4F46E5L to "Indigo",
    0xFF0EA5E9L to "Sky",
    0xFF10B981L to "Emerald",
    0xFF165B33L to "Pine",
    0xFFF59E0BL to "Amber",
    0xFFEF4444L to "Crimson",
    0xFFEC4899L to "Pink",
    0xFF8B5CF6L to "Violet",
    0xFF14B8A6L to "Teal",
    0xFF52525BL to "Slate",
)

private val fontChoices = listOf(
    FONT_SANS to "App Sans",
    FONT_MONO to "Monospace",
    FONT_SERIF to "Serif",
)

private val motionChoices = listOf(
    MOTION_EXPRESSIVE to "Expressive",
    MOTION_FLUID to "Fluid",
    MOTION_SNAPPY to "Snappy",
    MOTION_GENTLE to "Gentle",
    MOTION_REDUCED to "Reduced",
)

private fun saveDesignConfig(config: DesignConfig) {
    val clean = config.normalized()
    val encoded = if (clean == DesignConfig.Default) null else clean.encode()
    Settings.set(SettingChange.DesignConfig(encoded))
    Log.info("ui.design", "update preset=${clean.presetId} surface=${clean.surfaceId} controls=${clean.controlsId} nav=${clean.navBarId} atmo=${clean.atmosphereId}")
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ThemeStudioScreen() {
    val registry = LocalThemeRegistry.current
    val design = AppTheme.design
    val config = design.config
    val haptics = rememberHaptics()
    val context = LocalContext.current

    var showSaveDialog by remember { mutableStateOf(false) }
    var showImportDialog by remember { mutableStateOf(false) }
    var showHexDialog by remember { mutableStateOf(false) }

    fun update(transform: (DesignConfig) -> DesignConfig) {
        saveDesignConfig(transform(config))
    }

    Page(
        title = "Theme Studio",
        tag = "settings.theme_studio",
        actions = {
            IconAction(
                icon = Lucide.RotateCcw,
                onPress = {
                    haptics.tick()
                    saveDesignConfig(DesignConfig.Default.copy(savedPresets = config.savedPresets))
                    showToast("Theme reset", "Restored Material 3 Expressive defaults")
                },
                label = "Reset theme",
                kind = IconActionKind.Plain,
            )
        },
    ) { padding ->
        LazyColumn(
            Modifier.fillMaxSize().testTag("theme_studio.list"),
            contentPadding = PaddingValues(
                top = padding.calculateTopPadding() + 4.dp,
                bottom = padding.calculateBottomPadding() + 32.dp,
            ),
        ) {
            item("live_preview") {
                LiveThemePreviewCard(Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            }

            item("presets") {
                ListGroup("Presets") {
                    GroupSegment {
                        Row(
                            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            registry.presets.forEach { preset ->
                                val active = config.presetId == preset.id &&
                                    config.surfaceId == preset.config.surfaceId &&
                                    config.controlsId == preset.config.controlsId &&
                                    config.navBarId == preset.config.navBarId
                                StylePresetCard(
                                    preset = preset,
                                    selected = active,
                                    onClick = {
                                        haptics.tick()
                                        val next = preset.config.copy(savedPresets = config.savedPresets)
                                        saveDesignConfig(next)
                                        ThemeEffects.triggerForConfig(next, preset.previewAccent)
                                    },
                                )
                            }
                        }
                        if (config.savedPresets.isNotEmpty()) {
                            Spacer(Modifier.height(12.dp))
                            Text("Saved mixes", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Spacer(Modifier.height(6.dp))
                            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                config.savedPresets.forEach { saved ->
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        ChoiceChip(
                                            selected = config.presetId == saved.id,
                                            onClick = {
                                                haptics.tick()
                                                saveDesignConfig(saved.config.copy(presetId = saved.id, savedPresets = config.savedPresets))
                                            },
                                            label = saved.name,
                                            icon = Lucide.Sparkles,
                                        )
                                        IconAction(
                                            icon = Lucide.Trash2,
                                            onPress = {
                                                haptics.tick()
                                                update { it.copy(savedPresets = it.savedPresets.filterNot { p -> p.id == saved.id }) }
                                            },
                                            label = "Delete ${saved.name}",
                                            kind = IconActionKind.Plain,
                                        )
                                    }
                                }
                            }
                        }
                        Spacer(Modifier.height(12.dp))
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(
                                onPress = { showSaveDialog = true },
                                modifier = Modifier.weight(1f).testTag("theme_studio.save"),
                                variant = ButtonVariant.Tonal,
                                size = ButtonSize.Sm,
                                prefix = Lucide.BookmarkPlus,
                            ) { Text("Save mix", maxLines = 1) }
                            Button(
                                onPress = {
                                    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                                    cm?.setPrimaryClip(ClipData.newPlainText("Vitap Mate Theme", config.encodeShareable()))
                                    haptics.confirm()
                                    showToast("Theme copied", "Share this JSON or import it anytime", tone = ToastTone.Success)
                                },
                                modifier = Modifier.testTag("theme_studio.export"),
                                variant = ButtonVariant.Outline,
                                size = ButtonSize.Sm,
                                prefix = Lucide.Copy,
                            ) { Text("Copy", maxLines = 1) }
                            Button(
                                onPress = { showImportDialog = true },
                                modifier = Modifier.testTag("theme_studio.import"),
                                variant = ButtonVariant.Outline,
                                size = ButtonSize.Sm,
                                prefix = Lucide.Download,
                            ) { Text("Import", maxLines = 1) }
                        }
                    }
                }
            }

            item("engines") {
                ListGroup("Mix & match layers", footer = "Combine surfaces, controls, navigation bar and atmosphere from any installed theme pack.") {
                    GroupSegment {
                        AxisChipRow(
                            title = "Surface",
                            options = registry.surfaces.map { it.id to it.label },
                            selectedId = config.surfaceId,
                            onSelect = { id -> haptics.tick(); update { it.copy(surfaceId = id) } },
                        )
                        Spacer(Modifier.height(14.dp))
                        AxisChipRow(
                            title = "Controls",
                            options = registry.controls.map { it.id to it.label },
                            selectedId = config.controlsId,
                            onSelect = { id -> haptics.tick(); update { it.copy(controlsId = id) } },
                        )
                        Spacer(Modifier.height(14.dp))
                        AxisChipRow(
                            title = "Navigation bar",
                            options = registry.navBars.map { it.id to it.label },
                            selectedId = config.navBarId,
                            onSelect = { id -> haptics.tick(); update { it.copy(navBarId = id) } },
                        )
                        Spacer(Modifier.height(14.dp))
                        AxisChipRow(
                            title = "Atmosphere",
                            options = listOf(ATMOSPHERE_NONE to "None") + registry.atmospheres.map { it.id to it.label },
                            selectedId = config.atmosphereId,
                            onSelect = { id -> haptics.tick(); update { it.copy(atmosphereId = id) } },
                        )
                        if (config.atmosphereId != ATMOSPHERE_NONE) {
                            Spacer(Modifier.height(10.dp))
                            ParamSliderRow(
                                label = "Atmosphere intensity",
                                value = config.atmosphereIntensity,
                                range = 0f..1f,
                                valueText = "${(config.atmosphereIntensity * 100).roundToInt()}%",
                                onChange = { v -> update { it.copy(atmosphereIntensity = v) } },
                            )
                        }
                    }
                }
            }

            val activeParams = registry.activeParams(config)
            if (activeParams.isNotEmpty()) {
                item("pack_params") {
                    ListGroup("Active theme controls", footer = "Parameters declared dynamically by the currently selected theme modules.") {
                        GroupSegment {
                            activeParams.forEachIndexed { idx, param ->
                                if (idx > 0) Spacer(Modifier.height(10.dp))
                                val current = config.param(param.key, param.default, param.min, param.max)
                                val pct = (((current - param.min) / (param.max - param.min).coerceAtLeast(0.001f)) * 100f).roundToInt()
                                ParamSliderRow(
                                    label = param.label,
                                    value = current,
                                    range = param.min..param.max,
                                    valueText = if (param.unit.isNotEmpty()) "$pct${param.unit}" else "$pct%",
                                    onChange = { v -> update { it.withParam(param.key, v) } },
                                )
                            }
                        }
                    }
                }
            }

            item("geometry") {
                ListGroup("Geometry & typography") {
                    GroupSegment {
                        ParamSliderRow(
                            label = "Corner roundness",
                            value = config.cornerScale,
                            range = 0f..1.5f,
                            valueText = if (config.cornerScale <= 0.02f) "Sharp" else "${(config.cornerScale * 100).roundToInt()}%",
                            onChange = { v -> update { it.copy(cornerScale = v) } },
                        )
                        Spacer(Modifier.height(10.dp))
                        ParamSliderRow(
                            label = "Border weight",
                            value = config.borderScale,
                            range = 0f..2f,
                            valueText = "${(config.borderScale * 100).roundToInt()}%",
                            onChange = { v -> update { it.copy(borderScale = v) } },
                        )
                        Spacer(Modifier.height(10.dp))
                        ParamSliderRow(
                            label = "Shadow depth",
                            value = config.shadowScale,
                            range = 0f..2f,
                            valueText = "${(config.shadowScale * 100).roundToInt()}%",
                            onChange = { v -> update { it.copy(shadowScale = v) } },
                        )
                        Spacer(Modifier.height(10.dp))
                        ParamSliderRow(
                            label = "Spacing density",
                            value = config.densityScale,
                            range = 0.85f..1.15f,
                            valueText = when {
                                config.densityScale < 0.94f -> "Compact"
                                config.densityScale > 1.06f -> "Cozy"
                                else -> "Normal"
                            },
                            onChange = { v -> update { it.copy(densityScale = v) } },
                        )
                        Spacer(Modifier.height(14.dp))
                        AxisChipRow(
                            title = "Typography",
                            options = fontChoices,
                            selectedId = config.fontId,
                            onSelect = { id -> haptics.tick(); update { it.copy(fontId = id) } },
                        )
                        Spacer(Modifier.height(14.dp))
                        AxisChipRow(
                            title = "Motion feel",
                            options = motionChoices,
                            selectedId = config.motionId,
                            onSelect = { id -> haptics.tick(); update { it.copy(motionId = id) } },
                        )
                    }
                }
            }

            item("colors") {
                ListGroup("Theme colour & custom seed", footer = "Pick a pack palette, a custom accent colour, or follow your Appearance colour setting.") {
                    GroupSegment {
                        AxisChipRow(
                            title = "Theme palette",
                            options = listOf("" to "Follow App") + registry.palettes.map { it.id to it.label },
                            selectedId = if (config.customSeedArgb != null) "__seed__" else (config.paletteId ?: ""),
                            onSelect = { id ->
                                haptics.tick()
                                update { it.copy(paletteId = id.ifBlank { null }, customSeedArgb = null) }
                            },
                        )
                        Spacer(Modifier.height(14.dp))
                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                            Text("Custom accent seed", Modifier.weight(1f), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface)
                            Button(
                                onPress = { showHexDialog = true },
                                variant = ButtonVariant.Ghost,
                                size = ButtonSize.Sm,
                                prefix = Lucide.WandSparkles,
                            ) {
                                val hex = config.customSeedArgb?.let { "#%06X".format(it and 0xFFFFFF) } ?: "Hex…"
                                Text(hex)
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                        Row(
                            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            seedSwatches.forEach { (argb, label) ->
                                val selected = config.customSeedArgb == argb
                                Box(
                                    Modifier
                                        .size(38.dp)
                                        .clip(CircleShape)
                                        .background(Color(argb))
                                        .border(
                                            width = if (selected) 3.dp else 1.dp,
                                            color = if (selected) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.outlineVariant,
                                            shape = CircleShape,
                                        )
                                        .clickable(role = Role.RadioButton) {
                                            haptics.tick()
                                            update { it.copy(customSeedArgb = if (selected) null else argb, paletteId = null) }
                                        }
                                        .testTag("theme_studio.seed.${label.lowercase()}"),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    if (selected) Icon(Lucide.Check, null, Modifier.size(16.dp), tint = Color.White)
                                }
                            }
                        }
                    }
                }
            }

            item("design_lab") {
                DesignLabSection()
            }
        }
    }

    if (showSaveDialog) {
        var name by remember { mutableStateOf("") }
        AppDialog(
            onDismiss = { showSaveDialog = false },
            title = "Save custom mix",
            confirm = "Save",
            confirmEnabled = name.isNotBlank(),
            onConfirm = {
                val trimmed = name.trim()
                val id = "custom_" + trimmed.lowercase().replace(Regex("[^a-z0-9]+"), "_").trim('_').ifBlank { "mix" }
                val entry = SavedPreset(id, trimmed, config.withoutSaved().copy(presetId = id))
                val updated = config.savedPresets.filterNot { it.id == id } + entry
                saveDesignConfig(config.copy(presetId = id, savedPresets = updated))
                showSaveDialog = false
                showToast("Saved \"$trimmed\"", "Available in Presets", tone = ToastTone.Success)
            },
        ) {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it.take(24) },
                modifier = Modifier.fillMaxWidth(),
                singleLine = true,
                label = { Text("Theme name") },
                placeholder = { Text("Winter Glass") },
            )
        }
    }

    if (showImportDialog) {
        var raw by remember { mutableStateOf("") }
        val parsed = remember(raw) { DesignConfig.decodeShareable(raw) }
        AppDialog(
            onDismiss = { showImportDialog = false },
            title = "Import theme JSON",
            confirm = "Apply",
            confirmEnabled = parsed != null,
            onConfirm = {
                parsed?.let {
                    saveDesignConfig(it.copy(savedPresets = config.savedPresets))
                    showImportDialog = false
                    showToast("Theme applied", "Imported custom configuration", tone = ToastTone.Success)
                }
            },
        ) {
            OutlinedTextField(
                value = raw,
                onValueChange = { raw = it },
                modifier = Modifier.fillMaxWidth(),
                minLines = 3,
                maxLines = 6,
                label = { Text("Paste exported JSON") },
                supportingText = {
                    if (raw.isNotBlank() && parsed == null) Text("Invalid theme JSON")
                },
            )
        }
    }

    if (showHexDialog) {
        var hex by remember { mutableStateOf(config.customSeedArgb?.let { "%06X".format(it and 0xFFFFFF) } ?: "4F46E5") }
        val validArgb = remember(hex) {
            val clean = hex.trim().removePrefix("#")
            if (clean.length == 6 && clean.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }) {
                0xFF000000L or clean.toLong(16)
            } else null
        }
        AppDialog(
            onDismiss = { showHexDialog = false },
            title = "Custom accent colour",
            confirm = "Use colour",
            confirmEnabled = validArgb != null,
            onConfirm = {
                validArgb?.let { argb ->
                    update { it.copy(customSeedArgb = argb, paletteId = null) }
                    showHexDialog = false
                }
            },
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Box(
                    Modifier
                        .size(44.dp)
                        .clip(CircleShape)
                        .background(validArgb?.let(::Color) ?: MaterialTheme.colorScheme.surfaceContainerHighest)
                        .border(1.dp, MaterialTheme.colorScheme.outlineVariant, CircleShape),
                )
                OutlinedTextField(
                    value = hex,
                    onValueChange = { hex = it.take(7) },
                    modifier = Modifier.weight(1f),
                    singleLine = true,
                    prefix = { Text("#") },
                    label = { Text("Hex RGB") },
                )
            }
        }
    }
}

@Composable
private fun LiveThemePreviewCard(modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val design = AppTheme.design
    var previewTab by remember { mutableIntStateOf(0) }
    val previewFeatures = remember {
        listOf(
            Feature("p_tt", "Timetable", Lucide.Calendar) {},
            Feature("p_att", "Attendance", Lucide.GraduationCap) {},
            Feature("p_more", "More", Lucide.LayoutGrid) {},
        )
    }
    Box(
        modifier
            .fillMaxWidth()
            .height(228.dp)
            .clip(design.shapes.extraLarge)
            .border(1.dp, scheme.outlineVariant.copy(alpha = 0.55f), design.shapes.extraLarge),
    ) {
        BackdropHost(
            enabled = design.needsBackdrop,
            modifier = Modifier.fillMaxSize(),
            content = {
                // Rich layered backdrop so refracting glass lenses have vivid geometry to bend.
                Canvas(Modifier.fillMaxSize()) {
                    drawRect(
                        Brush.linearGradient(
                            colors = listOf(
                                scheme.background,
                                scheme.primaryContainer.copy(alpha = 0.55f),
                                scheme.tertiaryContainer.copy(alpha = 0.45f),
                            ),
                            start = Offset.Zero,
                            end = Offset(size.width, size.height),
                        ),
                    )
                    drawCircle(scheme.primary.copy(alpha = 0.28f), size.minDimension * 0.45f, Offset(size.width * 0.22f, size.height * 0.72f))
                    drawCircle(tones.success.base.copy(alpha = 0.22f), size.minDimension * 0.38f, Offset(size.width * 0.82f, size.height * 0.26f))
                }
                Column(Modifier.fillMaxSize().padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    SectionCard(title = "CSE3002 · Artificial Intelligence", subtitle = "AB1-304 · Next in 12 min") {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            StatusChip("86.4%", tones.success, solid = true)
                            ToneBadge("Safe · +3", tone = tones.accentTone)
                            Spacer(Modifier.weight(1f))
                            Text("Slot A1", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
                        }
                    }
                }
            },
            overlay = {
                FloatingNavBar(
                    tabs = previewFeatures,
                    position = { previewTab.toFloat() },
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 10.dp),
                    itemModifier = { idx, _ -> Modifier.clickable { previewTab = idx } },
                )
            },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DesignLabSection() {
    val tones = AppTheme.tones
    val activeConfig = AppTheme.design.config
    val scope = rememberCoroutineScope()
    var actionPhase by remember { mutableStateOf(ActionPhase.Idle) }
    var switchOn by remember { mutableStateOf(true) }
    var sliderVal by remember { mutableFloatStateOf(0.62f) }
    var confirmed by remember { mutableStateOf(false) }
    var chipIdx by remember { mutableIntStateOf(0) }

    LaunchedEffect(actionPhase) {
        if (actionPhase == ActionPhase.Busy) {
            delay(1100)
            actionPhase = ActionPhase.Done
        } else if (actionPhase == ActionPhase.Done) {
            delay(1600)
            actionPhase = ActionPhase.Idle
        }
    }

    ListGroup("Interactive Design Lab", footer = "Test every semantic control under your active style.") {
        GroupSegment {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onPress = { showToast("Primary pressed", "Toast rendered with active theme") }, variant = ButtonVariant.Primary, size = ButtonSize.Sm) {
                    Text("Primary")
                }
                Button(
                    onPress = {
                        ThemeEffects.triggerForConfig(activeConfig)
                        showToast("Theme effect!", "Tip: tap the top bar accent anytime for a surprise")
                    },
                    variant = ButtonVariant.Tonal,
                    size = ButtonSize.Sm,
                    prefix = Lucide.Sparkles,
                ) { Text("Spark") }
                Button(onPress = {}, variant = ButtonVariant.Outline, size = ButtonSize.Sm) { Text("Outline") }
                Button(onPress = {}, variant = ButtonVariant.Danger, size = ButtonSize.Sm) { Text("Danger") }
            }
            Spacer(Modifier.height(12.dp))
            ActionButton(
                phase = actionPhase,
                onPress = { scope.launch { actionPhase = ActionPhase.Busy } },
                idleLabel = "Sync VTOP",
                busyLabel = "Syncing…",
                doneLabel = "Synced",
                icon = Lucide.Sparkles,
            )
            Spacer(Modifier.height(12.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("Theory", "Lab", "All").forEachIndexed { idx, label ->
                    ChoiceChip(selected = chipIdx == idx, onClick = { chipIdx = idx }, label = label)
                }
                Spacer(Modifier.weight(1f))
                AppSwitch(checked = switchOn, onCheckedChange = { switchOn = it })
            }
            Spacer(Modifier.height(10.dp))
            AppSlider(value = sliderVal, onValueChange = { sliderVal = it })
            Spacer(Modifier.height(8.dp))
            ProgressBar(sliderVal, tones.accent)
            Spacer(Modifier.height(12.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                StatTile("89.2%", "Attendance", Modifier.weight(1f), tone = tones.success)
                StatTile("9.14", "CGPA", Modifier.weight(1f), tone = tones.accentTone)
            }
            Spacer(Modifier.height(12.dp))
            SlideToConfirm(
                label = "Slide to confirm outing",
                confirmedLabel = "Confirmed! Tap to reset",
                confirmed = confirmed,
                onConfirm = { confirmed = true },
                modifier = if (confirmed) Modifier.clickable { confirmed = false } else Modifier,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AxisChipRow(
    title: String,
    options: List<Pair<String, String>>,
    selectedId: String,
    onSelect: (String) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(title, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            options.forEach { (id, label) ->
                ChoiceChip(
                    selected = id == selectedId,
                    onClick = { onSelect(id) },
                    label = label,
                    modifier = Modifier.testTag("theme_studio.opt.$id"),
                )
            }
        }
    }
}

@Composable
private fun ParamSliderRow(
    label: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    valueText: String,
    onChange: (Float) -> Unit,
) {
    Column {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.width(8.dp))
            Text(valueText, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        AppSlider(value = value.coerceIn(range.start, range.endInclusive), onValueChange = onChange, valueRange = range)
    }
}
