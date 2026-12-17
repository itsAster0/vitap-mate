package vitapmate.features.faculty

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MapPin
import com.composables.icons.lucide.Search
import com.composables.icons.lucide.UserX
import com.composables.icons.lucide.X
import kotlinx.coroutines.launch
import vitapmate.core.FacultyDirectory
import vitapmate.core.PageId
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.data.rememberPage
import vitapmate.observability.StateRegistry
import vitapmate.observability.logAction
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonVariant
import vitapmate.ui.ChoiceChip
import vitapmate.ui.EmptyView
import vitapmate.ui.FacultyDetailSheet
import vitapmate.ui.HighlightedText
import vitapmate.ui.IconAction
import vitapmate.ui.LocalContentPadding
import vitapmate.ui.PageScaffold
import vitapmate.ui.ScrollToTopOnReselect
import vitapmate.ui.SkeletonList
import vitapmate.ui.Space
import vitapmate.ui.ToneBadge
import vitapmate.ui.UpdatedFooter
import vitapmate.ui.rememberSyncedTextFieldState
import vitapmate.ui.tappable

@Composable
fun FacultyScreen() {
    val page = rememberPage<FacultyDirectory>(PageId.Faculty)
    PageScaffold(
        page.state,
        { page.refresh("pull") },
        isEmpty = { it.entries.isEmpty() },
        empty = { EmptyView(Lucide.UserX, "No faculty listed yet", Modifier.testTag("faculty.empty"), "Pull down to check VTOP again.") },
        modifier = Modifier.testTag("screen.faculty"),
        loading = { SkeletonList(Modifier.padding(Space.sm), count = 8, height = 76.dp) },
    ) { FacultyContent(it) }
}

@Composable
private fun FacultyContent(data: FacultyDirectory) {
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    // A fetched detail adds a cabin and email to the saved directory but not a newer date, so the
    // page watch has nothing new to send: the saved copy is read again here.
    var directory by remember(data) { mutableStateOf(data) }
    var query by rememberSaveable { mutableStateOf("") }
    var pickedSchool by rememberSaveable { mutableStateOf<String?>(null) }
    var openId by rememberSaveable { mutableStateOf<String?>(null) }
    val school = pickedSchool?.takeIf { it in directory.schools }
    val index = remember(directory) { FacultyIndex(directory.entries) }
    val results = remember(index, query, school) { index.search(query, school) }
    val open = remember(directory, openId) { openId?.let { id -> directory.entries.firstOrNull { it.empId == id } } }
    val list = rememberLazyListState()
    ScrollToTopOnReselect(list)
    LaunchedEffect(directory, results, school, query.isBlank(), open != null) {
        StateRegistry.report(
            "ui.faculty",
            mapOf(
                "entries" to directory.entries.size,
                "shown" to results.size,
                "withCabin" to directory.entries.count { it.cabin != null },
                "school" to school,
                "searching" to query.isNotBlank(),
                "sheet" to (open != null),
            ),
        )
    }
    DisposableEffect(Unit) { onDispose { StateRegistry.remove("ui.faculty") } }

    fun pick(next: String?) {
        pickedSchool = next
        list.requestScrollToItem(0)
        scope.logAction("faculty.school", "ui.faculty", "school ${next ?: "all"}", mapOf("school" to (next ?: "all")))
    }

    Column(Modifier.fillMaxSize()) {
        FacultySearch(
            query,
            {
                query = it
                list.requestScrollToItem(0)
            },
            Modifier.padding(horizontal = Space.sm, vertical = Space.xs),
        )
        if (directory.schools.size > 1) SchoolChips(directory.schools, school, ::pick)
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth().testTag("faculty.list"),
            list,
            contentPadding = PaddingValues(
                start = Space.sm,
                top = Space.xs,
                end = Space.sm,
                bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg,
            ),
            verticalArrangement = Arrangement.spacedBy(ListItemDefaults.SegmentedGap),
        ) {
            if (results.isEmpty()) {
                item("no_results") {
                    Box(Modifier.fillMaxWidth().testTag("faculty.no_results"), Alignment.Center) {
                        EmptyView(
                            Lucide.Search,
                            "No faculty found",
                            message = "Try another name, school or cabin. Cabins and emails can be searched once you've opened that person's details.",
                            action = {
                                Button(
                                    {
                                        query = ""
                                        pickedSchool = null
                                    },
                                    Modifier.testTag("faculty.clear_filters"),
                                    ButtonVariant.Tonal,
                                ) { Text("Clear filters") }
                            },
                        )
                    }
                }
            }
            itemsIndexed(results, key = { _, match -> match.member.empId }) { i, match ->
                val member = match.member
                FacultyRow(match, rowShape(i, results.size), {
                    focus.clearFocus()
                    openId = member.empId
                    scope.logAction("faculty.open", "ui.faculty", "open faculty", mapOf("cabin_known" to "${member.cabin != null}"))
                })
            }
            item("updated") { UpdatedFooter() }
        }
    }

    open?.let { member ->
        FacultyDetailSheet(
            member,
            "ui.faculty",
            onDismiss = { openId = null },
            onFetched = {
                scope.launch {
                    // A failure is in the log already; the list keeps what it shows.
                    attempt { coreFlow("faculty.reread") { core, id -> core.cachedFaculty(id) } }.getOrNull()?.let { directory = it }
                }
            },
        )
    }
}

@Composable
private fun FacultySearch(query: String, onQuery: (String) -> Unit, modifier: Modifier = Modifier) {
    val fill = MaterialTheme.colorScheme.surfaceContainerHigh
    TextField(
        rememberSyncedTextFieldState(query, onQuery),
        modifier.fillMaxWidth().testTag("faculty.search"),
        placeholder = { Text("Search name, school, cabin…") },
        leadingIcon = { Icon(Lucide.Search, null, Modifier.size(18.dp)) },
        trailingIcon = {
            if (query.isNotEmpty()) IconAction(Lucide.X, { onQuery("") }, "Clear search", Modifier.testTag("faculty.search.clear"))
        },
        lineLimits = TextFieldLineLimits.SingleLine,
        shape = AppTheme.shapes.pill,
        colors = TextFieldDefaults.colors(
            focusedContainerColor = fill,
            unfocusedContainerColor = fill,
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
        ),
    )
}

@Composable
private fun SchoolChips(schools: List<String>, selected: String?, onPick: (String?) -> Unit) = LazyRow(
    Modifier.fillMaxWidth().testTag("faculty.schools"),
    contentPadding = PaddingValues(horizontal = Space.sm, vertical = Space.xs),
    horizontalArrangement = Arrangement.spacedBy(Space.sm),
) {
    item("all") { ChoiceChip(selected == null, { onPick(null) }, "All", Modifier.testTag("faculty.school.all")) }
    items(schools, key = { "school:$it" }) { school ->
        ChoiceChip(selected == school, { onPick(school.takeIf { it != selected }) }, school, Modifier.testTag("faculty.school.$school"))
    }
}

/** One list of segments: the first and last rows get the large outer corners. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun rowShape(index: Int, count: Int): Shape =
    if (count == 1) MaterialTheme.shapes.extraLarge else ListItemDefaults.segmentedShapes(index, count).shape

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FacultyRow(match: FacultyMatch, shape: Shape, onOpen: () -> Unit, modifier: Modifier = Modifier) {
    val member = match.member
    val scheme = MaterialTheme.colorScheme
    val tone = AppTheme.tones.accentTone
    Row(
        modifier.fillMaxWidth().tappable(onOpen, "Open details", Role.Button).clip(shape).background(AppTheme.colors.card)
            .heightIn(min = 72.dp).padding(horizontal = Space.lg, vertical = Space.md).testTag("faculty.row.${member.empId}"),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(46.dp).background(tone.subtle, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
            Text(member.initials, style = MaterialTheme.typography.titleSmallEmphasized, color = tone.onSubtle)
        }
        Column(Modifier.weight(1f)) {
            HighlightedText(member.name, match.marksIn(FacultyField.Name), MaterialTheme.typography.titleMedium, scheme.onSurface, maxLines = 2)
            for ((line, marks) in remember(match) { listOf(match.about, match.hidden) }) {
                if (line.isNotEmpty()) HighlightedText(line, marks, MaterialTheme.typography.bodySmall, scheme.onSurfaceVariant, maxLines = 2)
            }
        }
        member.cabin?.let { ToneBadge(it, Modifier.widthIn(max = 120.dp), icon = Lucide.MapPin, highlights = match.marksIn(FacultyField.Cabin)) }
    }
}
