package vitapmate.features.developer

import androidx.compose.animation.core.*
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.*
import com.composables.icons.lucide.Ban
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Search
import com.composables.icons.lucide.Unplug
import com.composables.icons.lucide.X
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import vitapmate.core.FlowState
import vitapmate.core.LogLevel
import vitapmate.core.LogLine
import vitapmate.ui.AppTheme
import vitapmate.ui.Radii
import vitapmate.ui.Tone
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberSyncedTextFieldState

fun clock(t: Long): String = SimpleDateFormat("HH:mm:ss", Locale.ROOT).format(Date(t))

/** "46 ms", "8.4 s", "27 s", "2m 5s". */
internal fun flowMs(ms: Long): String = when {
    ms < 1_000 -> "${ms.coerceAtLeast(0)} ms"
    ms < 10_000 -> "%.1f s".format(ms / 1000.0)
    ms < 60_000 -> "${ms / 1000} s"
    else -> "${ms / 60_000}m ${ms % 60_000 / 1000}s"
}

/** A line's offset in its flow: "0", "+142ms", "+4.26s", "+12.4s". */
internal fun offsetText(ms: Long): String = when {
    ms <= 0 -> "0"
    ms < 1_000 -> "+${ms}ms"
    ms < 10_000 -> "+%.2fs".format(ms / 1000.0)
    else -> "+%.1fs".format(ms / 1000.0)
}

/** One line as text, for the clipboard. */
internal fun lineText(l: LogLine): String =
    "${clock(l.t)} ${l.level.name} ${l.src} ${l.msg}" + if (l.fields.isEmpty()) "" else " " + l.fields.entries.joinToString(" ") { (k, v) -> "$k=$v" }

@Composable
internal fun flowTone(state: FlowState): Tone = when (state) {
    FlowState.RUNNING -> AppTheme.tones.accentTone
    FlowState.DONE -> AppTheme.tones.success
    FlowState.FAILED -> AppTheme.tones.danger
    FlowState.CANCELLED, FlowState.CUT_OFF -> neutralTone
}

internal fun flowHead(state: FlowState): String = when (state) {
    FlowState.RUNNING -> "Running"
    FlowState.DONE -> "Done"
    FlowState.FAILED -> "Failed"
    FlowState.CANCELLED -> "Cancelled"
    FlowState.CUT_OFF -> "Cut off"
}

/** Expressive loader while it runs; a check, cross, ban or unplug after (cookie when it did or failed something). */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun FlowGlyph(state: FlowState, size: Dp) {
    if (state == FlowState.RUNNING) {
        LoadingIndicator(Modifier.size(size))
        return
    }
    val tone = flowTone(state)
    val cookie = state == FlowState.DONE || state == FlowState.FAILED
    val icon = when (state) {
        FlowState.FAILED -> Lucide.X
        FlowState.CANCELLED -> Lucide.Ban
        FlowState.CUT_OFF -> Lucide.Unplug
        else -> Lucide.Check
    }
    Box(Modifier.size(size).background(tone.subtle, if (cookie) MaterialShapes.Cookie9Sided.toShape() else CircleShape), Alignment.Center) {
        Icon(icon, flowHead(state), Modifier.size(size * 0.46f), tint = if (cookie) tone.base else tone.onSubtle)
    }
}

/** A small pill: route, fallback, outcome, line count. */
@Composable
internal fun FlowPill(text: String, tone: Tone? = null, icon: ImageVector? = null, lead: (@Composable () -> Unit)? = null) {
    val scheme = MaterialTheme.colorScheme
    val fg = tone?.onSubtle ?: scheme.onSurfaceVariant
    Row(
        Modifier.background(tone?.subtle ?: scheme.surfaceContainerHighest, RoundedCornerShape(Radii.pill)).padding(horizontal = 8.dp, vertical = 3.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        lead?.invoke()
        icon?.let { Icon(it, null, Modifier.size(12.dp), tint = tone?.base ?: fg) }
        Text(text, style = MaterialTheme.typography.labelMedium.nums(), color = fg, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A dot that breathes while something is live. */
@Composable
internal fun LivePulse(color: Color, modifier: Modifier = Modifier) {
    val alpha by rememberInfiniteTransition(label = "live").animateFloat(1f, 0.25f, infiniteRepeatable(tween(800), RepeatMode.Reverse), label = "live-alpha")
    Box(modifier.size(8.dp).drawBehind { drawCircle(color.copy(alpha = alpha)) })
}

/** A filled pill search field with a clear button. */
@Composable
internal fun PillSearch(query: String, hint: String, tag: String, modifier: Modifier = Modifier, compact: Boolean = false, onQuery: (String) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val icon = if (compact) 18.dp else 20.dp
    TextField(
        rememberSyncedTextFieldState(query, onQuery),
        modifier.fillMaxWidth().testTag(tag),
        placeholder = { Text(hint) },
        leadingIcon = { Icon(Lucide.Search, null, Modifier.size(icon)) },
        trailingIcon = if (query.isEmpty()) null else ({ IconButton({ onQuery("") }) { Icon(Lucide.X, "Clear", Modifier.size(icon)) } }),
        lineLimits = TextFieldLineLimits.SingleLine,
        textStyle = if (compact) MaterialTheme.typography.bodyMedium else MaterialTheme.typography.bodyLarge,
        shape = CircleShape,
        colors = TextFieldDefaults.colors(
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
            focusedContainerColor = scheme.surfaceContainerHigh,
            unfocusedContainerColor = scheme.surfaceContainerHigh,
        ),
    )
}

/** One horizontally scrolling row of chips, groups split by a thin divider. */
@Composable
internal fun ChipRow(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
    Row(
        modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

@Composable
internal fun ChipDivider() = VerticalDivider(Modifier.height(24.dp).padding(horizontal = 2.dp), color = MaterialTheme.colorScheme.outlineVariant)

/** A filter chip with a check when on and an optional count. */
@Composable
internal fun PickChip(on: Boolean, label: String, tag: String, count: UInt? = null, tone: Tone? = null, onClick: () -> Unit) {
    val haptics = rememberHaptics()
    val scheme = MaterialTheme.colorScheme
    FilterChip(
        on,
        { haptics.tick(); onClick() },
        {
            Text(
                buildAnnotatedString {
                    append(label)
                    count?.let { withStyle(SpanStyle(color = if (on) Color.Unspecified else scheme.onSurfaceVariant.copy(alpha = 0.8f))) { append("  $it") } }
                },
                style = MaterialTheme.typography.labelLarge.nums(),
            )
        },
        Modifier.testTag(tag),
        leadingIcon = if (on) ({ Icon(Lucide.Check, null, Modifier.size(16.dp)) }) else null,
        colors = if (tone == null) FilterChipDefaults.filterChipColors() else FilterChipDefaults.filterChipColors(
            selectedContainerColor = tone.subtle,
            selectedLabelColor = tone.onSubtle,
            selectedLeadingIconColor = tone.base,
        ),
    )
}

internal val LEVELS = listOf(LogLevel.TRACE to "All", LogLevel.INFO to "Info", LogLevel.WARN to "Warnings", LogLevel.ERROR to "Errors")

/** Segmented-card corners: round outside, tight between neighbours (as Activity). */
internal fun flowSegment(i: Int, last: Int) = RoundedCornerShape(
    topStart = if (i == 0) Radii.xl else 6.dp,
    topEnd = if (i == 0) Radii.xl else 6.dp,
    bottomEnd = if (i == last) Radii.xl else 6.dp,
    bottomStart = if (i == last) Radii.xl else 6.dp,
)
