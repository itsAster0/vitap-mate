package vitapmate.features.outing

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.CalendarX
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Plus
import vitapmate.domain.OutingFact
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.Space
import vitapmate.ui.heroCookie
import vitapmate.ui.nums

/**
 * The form's rules as a header card (the accent fill while open): the facts as a joined block
 * (a small label over a short value, two to a row, an odd last one filling its row), and a full-width New
 * request. While VTOP takes no applications: a neutral card saying so, with VTOP's [notice], and
 * the button off.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun RulesPanel(open: Boolean, notice: String, facts: List<OutingFact>, onApply: () -> Unit, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    Column(
        modifier.fillMaxWidth().clip(MaterialTheme.shapes.extraLarge)
            .background(if (open) AppTheme.tones.accentTone.subtle else scheme.surfaceContainerHigh)
            .then(if (open) Modifier.heroCookie() else Modifier)
            .testTag("outing.rules").padding(Space.lg),
    ) {
        if (!open) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(44.dp).background(scheme.secondaryContainer, MaterialShapes.Cookie7Sided.toShape()), Alignment.Center) {
                    Icon(Lucide.CalendarX, null, Modifier.size(20.dp), tint = scheme.onSecondaryContainer)
                }
                Spacer(Modifier.width(Space.md))
                Column(Modifier.weight(1f)) {
                    Text("Applications are closed", style = MaterialTheme.typography.titleSmallEmphasized)
                    if (notice.isNotBlank()) {
                        Spacer(Modifier.height(2.dp))
                        Text(notice, Modifier.testTag("outing.notice"), style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
                    }
                }
            }
            Spacer(Modifier.height(Space.md))
        }
        if (facts.isNotEmpty()) {
            // Two to a row; an odd last one fills its row.
            Column(Modifier.clip(MaterialTheme.shapes.large), verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                facts.chunked(2).forEach { row ->
                    Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap)) {
                        row.forEach { fact ->
                            Column(
                                Modifier.weight(1f).fillMaxHeight()
                                    .background(AppTheme.colors.card, MaterialTheme.shapes.extraSmall)
                                    .padding(horizontal = 10.dp, vertical = 10.dp),
                            ) {
                                Text(fact.label, style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant)
                                Text(fact.value, style = MaterialTheme.typography.titleSmall.nums())
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(Space.lg))
        }
        Button(if (open) onApply else null, Modifier.fillMaxWidth().testTag("outing.apply"), prefix = Lucide.Plus) {
            Text(if (open) "New request" else "Applications closed")
        }
    }
}
