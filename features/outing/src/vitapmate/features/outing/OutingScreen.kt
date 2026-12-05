package vitapmate.features.outing

import com.composables.icons.lucide.CalendarDays
import com.composables.icons.lucide.MapPin
import com.composables.icons.lucide.Lucide
import androidx.compose.animation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import vitapmate.core.OutingKind
import vitapmate.observability.logAction
import vitapmate.ui.ConnectedChoice
import vitapmate.ui.Space

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun OutingScreen() {
    var tab by rememberSaveable { mutableStateOf(OutingKind.GENERAL) }
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize()) {
        ConnectedChoice(
            listOf(OutingKind.GENERAL, OutingKind.WEEKEND),
            tab,
            onSelect = { kind ->
                tab = kind
                scope.logAction("outing.tab", "ui.outing", "tab ${kind.key}", mapOf("tab" to kind.key))
            },
            tag = "outing.tab",
            key = { it.key },
            label = { if (it == OutingKind.GENERAL) "General" else "Weekend" },
            icon = { if (it == OutingKind.GENERAL) Lucide.MapPin else Lucide.CalendarDays },
            labelOnSelected = true,
            modifier = Modifier.padding(start = Space.sm, top = Space.xs, end = Space.sm, bottom = Space.sm),
        )
        val effects = MaterialTheme.motionScheme.defaultEffectsSpec<Float>()
        AnimatedContent(tab, Modifier.weight(1f), transitionSpec = { fadeIn(effects) togetherWith fadeOut(effects) }, label = "outing-tab") { kind ->
            OutingList(kind)
        }
    }
}

internal val OutingKind.key get() = name.lowercase()
