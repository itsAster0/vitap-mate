package vitapmate.features.login

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.CalendarRange
import com.composables.icons.lucide.Lucide
import kotlinx.coroutines.launch
import vitapmate.data.SemesterChoice
import vitapmate.observability.Log
import vitapmate.observability.flow
import vitapmate.ui.Button
import vitapmate.ui.ProblemBanner
import vitapmate.ui.SemesterList
import vitapmate.ui.Space

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ChooseSemester() {
    val scheme = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    val items = SemesterChoice.semesters?.items.orEmpty()
    val problem = SemesterChoice.problem
    LaunchedEffect(Unit) {
        flow("semesters.choose") { f ->
            val cached = SemesterChoice.readCache(f)
            Log.info("ui.semesters", "choose open", f, mapOf("cached" to "${cached?.items?.size ?: 0}"))
        }
        SemesterChoice.refresh("choose")
    }

    Box(Modifier.fillMaxSize().background(scheme.background).systemBarsPadding().testTag("semester.choose.screen"), Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxSize().padding(horizontal = Space.xl), horizontalAlignment = Alignment.CenterHorizontally) {
            Spacer(Modifier.height(Space.xxl))
            Box(Modifier.size(72.dp).background(scheme.primaryContainer, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
                Icon(Lucide.CalendarRange, null, Modifier.size(32.dp), tint = scheme.onPrimaryContainer)
            }
            Spacer(Modifier.height(Space.lg))
            Text("Choose your semester", style = MaterialTheme.typography.headlineMediumEmphasized, textAlign = TextAlign.Center)
            Spacer(Modifier.height(Space.sm))
            Text(
                "The app shows this semester's timetable, attendance and marks. You can change it later in Settings.",
                style = MaterialTheme.typography.bodyLarge,
                color = scheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            Spacer(Modifier.height(Space.lg))
            AnimatedVisibility(problem != null) {
                problem?.let {
                    val retry: () -> Unit = { scope.launch { SemesterChoice.refresh("retry") } }
                    ProblemBanner(it, onDismiss = {}, Modifier.padding(bottom = Space.sm).testTag("semester.choose.problem"), onRetry = retry)
                }
            }
            Box(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) {
                when {
                    items.isNotEmpty() -> SemesterList(
                        items,
                        chosen,
                        { chosen = it },
                        Modifier.fillMaxSize().testTag("semester.choose.list"),
                        PaddingValues(bottom = Space.lg),
                    )
                    SemesterChoice.loading || problem == null -> LoadingIndicator(Modifier.size(48.dp).testTag("semester.choose.loading"))
                }
            }
            val canContinue = chosen != null && items.any { it.id == chosen }
            Button(
                if (canContinue) {
                    {
                        val id = chosen
                        if (id != null) scope.launch {
                            flow("semesters.choose") { f -> Log.info("ui.semesters", "choose pick", f, mapOf("semester" to id)) }
                            SemesterChoice.pick(id)
                        }
                    }
                } else null,
                Modifier.fillMaxWidth().heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("semester.choose.continue"),
            ) {
                Text("Continue", style = MaterialTheme.typography.titleSmall)
            }
            Spacer(Modifier.height(Space.lg))
        }
    }
}
