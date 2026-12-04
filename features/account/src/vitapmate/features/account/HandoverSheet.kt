package vitapmate.features.account

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextAlign
import com.composables.icons.lucide.Bot
import com.composables.icons.lucide.Check
import com.composables.icons.lucide.Globe
import com.composables.icons.lucide.KeyRound
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Puzzle
import com.composables.icons.lucide.TimerOff
import com.composables.icons.lucide.TriangleAlert
import kotlinx.coroutines.delay
import vitapmate.core.ConsentAnswer
import vitapmate.core.ConsentAsk
import vitapmate.core.HandoverAnswer
import vitapmate.core.HandoverAsk
import vitapmate.core.HandoverSheetPhase
import vitapmate.data.AppStore
import vitapmate.data.Consent
import vitapmate.data.byAiApp
import vitapmate.data.who
import vitapmate.ui.nums
import vitapmate.ui.AppTheme
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberNow
import vitapmate.ui.AppSheet
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.*
import androidx.compose.ui.unit.dp
import vitapmate.ui.Space

/** How long the "signed in" sheet stays before it closes itself. */
private const val SENT_CLOSE_MS = 2_500L

/**
 * Rust's active [ConsentAsk.Handover] as the approve sheet: the key that asked and the address it
 * asked from, Deny or Approve, then sending until the server took the session (or why not). Swiping
 * it away is Deny. The server's host sits at the bottom. Test tags `handover.*`.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class, ExperimentalComposeUiApi::class)
@Composable
fun HandoverSheet() {
    val shown = AppStore.view.consent as? ConsentAsk.Handover ?: return
    val haptics = rememberHaptics()
    val scheme = MaterialTheme.colorScheme
    fun close() {
        val mapped = ConsentAnswer.Handover(
            if (shown.phase is HandoverSheetPhase.Asking) HandoverAnswer.DENY else HandoverAnswer.DISMISS,
        )
        Consent.answer(shown.flow, shown.id, mapped)
    }
    if (shown.phase is HandoverSheetPhase.Sent) LaunchedEffect(shown) {
        haptics.confirm()
        delay(SENT_CLOSE_MS)
        close()
    }
    AppSheet(::close, "handover.sheet", haptic = false) {
        // No taps through an overlay another app draws over the sheet (tapjacking).
        val view = LocalView.current
        DisposableEffect(view) { view.filterTouchesWhenObscured = true; onDispose {} }
        Column(
            Modifier.fillMaxWidth().padding(horizontal = Space.xl).padding(bottom = Space.lg),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val ask = shown.ask
            Hero(shown)
            Text(
                title(shown),
                Modifier.fillMaxWidth().semantics { heading() }.testTag("handover.title"),
                style = MaterialTheme.typography.headlineSmall,
                color = scheme.onSurface,
                textAlign = TextAlign.Center,
            )
            Text(
                subtitle(shown),
                Modifier.padding(top = 8.dp),
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Details(ask, Modifier.padding(top = 20.dp))
            if (shown.phase is HandoverSheetPhase.Asking) Countdown(ask, Modifier.padding(top = 14.dp))
            Actions(
                shown.phase,
                Modifier.padding(top = 16.dp),
                onAnswer = { approve ->
                    if (shown.phase !is HandoverSheetPhase.Asking) return@Actions
                    if (approve) haptics.confirm()
                    Consent.answer(
                        shown.flow,
                        shown.id,
                        ConsentAnswer.Handover(if (approve) HandoverAnswer.APPROVE else HandoverAnswer.DENY),
                    )
                },
                onClose = ::close,
            )
            ServerFooter(ask.server, Modifier.padding(top = 14.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Hero(shown: ConsentAsk.Handover) {
    val tones = AppTheme.tones
    val look = when (shown.phase) {
        HandoverSheetPhase.Sent -> HeroLook(MaterialShapes.Sunny, tones.success.subtle, tones.success.onSubtle, Lucide.Check)
        is HandoverSheetPhase.Failed -> HeroLook(MaterialShapes.Cookie7Sided, tones.danger.subtle, tones.danger.onSubtle, Lucide.TriangleAlert)
        HandoverSheetPhase.Expired -> HeroLook(MaterialShapes.Cookie7Sided, MaterialTheme.colorScheme.surfaceContainerHighest, MaterialTheme.colorScheme.onSurfaceVariant, Lucide.TimerOff)
        else -> HeroLook(MaterialShapes.Cookie7Sided, tones.accent, tones.onAccent, if (shown.ask.byAiApp) Lucide.Bot else Lucide.Puzzle)
    }
    Box(Modifier.padding(bottom = 14.dp).size(64.dp).background(look.background, look.shape.toShape()), Alignment.Center) {
        Icon(look.icon, null, Modifier.size(28.dp), tint = look.tint)
    }
}

private data class HeroLook(val shape: androidx.graphics.shapes.RoundedPolygon, val background: Color, val tint: Color, val icon: ImageVector)

private fun title(shown: ConsentAsk.Handover) = when (shown.phase) {
    HandoverSheetPhase.Asking, HandoverSheetPhase.Sending -> "Sign in ${shown.ask.who}?"
    HandoverSheetPhase.Sent -> "${shown.ask.who} is signed in"
    is HandoverSheetPhase.Failed -> "Couldn't sign in ${shown.ask.who}"
    HandoverSheetPhase.Expired -> "This request expired"
}

private fun subtitle(shown: ConsentAsk.Handover) = when (val phase = shown.phase) {
    HandoverSheetPhase.Asking -> if (shown.ask.byAiApp) {
        "An AI app wants a live VTOP session for a page its tools don't cover."
    } else {
        "It wants a live VTOP session for this browser."
    }
    HandoverSheetPhase.Sending -> "Getting your VTOP session and sending it."
    HandoverSheetPhase.Sent -> "VTOP is opening there. This closes in a moment."
    is HandoverSheetPhase.Failed -> phase.reason
    HandoverSheetPhase.Expired -> "It waited too long. Ask again from ${shown.ask.who}."
}

/** The key, then the address it asked from (none for an AI app). */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Details(ask: HandoverAsk, modifier: Modifier = Modifier) {
    val tones = AppTheme.tones
    val now by rememberNow(1_000)
    Column(modifier.fillMaxWidth().clip(MaterialTheme.shapes.largeIncreased), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
        DetailRow(
            Lucide.KeyRound,
            "Key",
            ask.who,
            tag = "handover.key",
            chip = DetailChip(if (ask.byAiApp) "AI app" else "Extension", tones.accentTone.subtle, tones.accentTone.onSubtle),
        )
        ask.asker?.ip?.let { ip ->
            DetailRow(
                Lucide.Globe,
                "Asked from",
                ip.address,
                tag = "handover.ip",
                mono = true,
                note = ask.askedAt?.let { agoText(now - it) },
                chip = if (ip.seen) DetailChip("Seen before", tones.success.subtle, tones.success.onSubtle) else DetailChip("New IP", tones.warning.subtle, tones.warning.onSubtle),
                warn = !ip.seen,
            )
        }
    }
}

private data class DetailChip(val text: String, val background: Color, val content: Color)

@Composable
private fun DetailRow(icon: ImageVector, label: String, value: String, tag: String, mono: Boolean = false, note: String? = null, chip: DetailChip? = null, warn: Boolean = false) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    Row(
        Modifier.fillMaxWidth().background(scheme.surfaceContainerHigh, MaterialTheme.shapes.extraSmall).padding(horizontal = 14.dp, vertical = 12.dp).testTag(tag),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            Modifier.size(36.dp).background(if (warn) tones.warning.subtle else scheme.surfaceContainerHighest, MaterialTheme.shapes.medium),
            Alignment.Center,
        ) { Icon(icon, null, Modifier.size(18.dp), tint = if (warn) tones.warning.onSubtle else tones.accentTone.base) }
        Column(Modifier.weight(1f)) {
            Text(label, style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
            Text(
                value,
                style = MaterialTheme.typography.titleMedium.let { if (mono) it.nums() else it },
                color = scheme.onSurface,
            )
            note?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant) }
        }
        chip?.let {
            Text(
                it.text,
                Modifier.background(it.background, CircleShape).padding(horizontal = 10.dp, vertical = 4.dp),
                style = MaterialTheme.typography.labelMedium,
                color = it.content,
                maxLines = 1,
            )
        }
    }
}

/** Time left to answer, as a wavy line that empties. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Countdown(ask: HandoverAsk, modifier: Modifier = Modifier) {
    val expiresAt = ask.expiresAt ?: return
    val scheme = MaterialTheme.colorScheme
    val now by rememberNow(1_000)
    val total = remember(ask) { (expiresAt - (ask.askedAt ?: System.currentTimeMillis())).coerceAtLeast(1) }
    val left = (expiresAt - now).coerceAtLeast(0)
    Row(modifier.fillMaxWidth().testTag("handover.countdown"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        LinearWavyProgressIndicator(
            progress = { (left.toFloat() / total).coerceIn(0f, 1f) },
            modifier = Modifier.weight(1f),
            color = AppTheme.tones.accentTone.base,
            trackColor = scheme.surfaceContainerHighest,
        )
        Text("%d:%02d left".format(left / 60_000, left / 1000 % 60), style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Actions(phase: HandoverSheetPhase, modifier: Modifier = Modifier, onAnswer: (Boolean) -> Unit, onClose: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        val tall = Modifier.heightIn(min = 56.dp)
        when (phase) {
            HandoverSheetPhase.Asking, HandoverSheetPhase.Sending -> {
                val sending = phase is HandoverSheetPhase.Sending
                FilledTonalButton(
                    onClick = { onAnswer(false) },
                    modifier = tall.weight(1f).testTag("handover.deny"),
                    enabled = !sending,
                    shapes = ButtonDefaults.shapes(RoundedCornerShape(28.dp, 10.dp, 10.dp, 28.dp)),
                    colors = ButtonDefaults.filledTonalButtonColors(scheme.surfaceContainerHighest, scheme.onSurface),
                ) { Text("Deny", maxLines = 1) }
                Button(
                    onClick = { onAnswer(true) },
                    modifier = tall.weight(1.4f).testTag("handover.approve"),
                    enabled = !sending,
                    shapes = ButtonDefaults.shapes(RoundedCornerShape(10.dp, 28.dp, 28.dp, 10.dp)),
                ) {
                    if (sending) LoadingIndicator(Modifier.size(28.dp), color = scheme.onSurfaceVariant) else Text("Approve", maxLines = 1)
                }
            }
            else -> FilledTonalButton(
                onClick = onClose,
                modifier = tall.weight(1f).testTag("handover.close"),
                colors = ButtonDefaults.filledTonalButtonColors(scheme.surfaceContainerHighest, scheme.onSurface),
            ) { Text(if (phase is HandoverSheetPhase.Sent) "Done" else "Close", maxLines = 1) }
        }
    }
}

/** "Sent through vmate.aster0.dev", by a small flower. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ServerFooter(server: String, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Row(modifier.testTag("handover.server"), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(Modifier.size(14.dp).background(scheme.onSurfaceVariant, MaterialShapes.Flower.toShape()))
        Text("Sent through ", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        Text(server, Modifier.padding(start = 0.dp), style = MaterialTheme.typography.labelMedium, color = scheme.onSurface)
    }
}

private fun agoText(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return if (s < 60) "Asked $s s ago" else "Asked ${s / 60} min ago"
}
