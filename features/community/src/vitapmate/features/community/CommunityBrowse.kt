package vitapmate.features.community

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.ArrowUp
import com.composables.icons.lucide.ArrowUpDown
import com.composables.icons.lucide.Globe
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Search
import com.composables.icons.lucide.Shapes
import com.composables.icons.lucide.Smartphone
import com.composables.icons.lucide.Wrench
import com.composables.icons.lucide.X
import vitapmate.core.CommunityPage
import vitapmate.core.CommunityProject
import vitapmate.ui.AppTheme
import vitapmate.ui.Button
import vitapmate.ui.ButtonSize
import vitapmate.ui.ButtonVariant
import vitapmate.ui.ChoiceChip
import vitapmate.ui.EmptyView
import vitapmate.ui.IconAction
import vitapmate.ui.readableOn
import vitapmate.ui.rememberSyncedTextFieldState

enum class CommunitySort { Default, MostUpvoted, Name }

private val KIND_ORDER = listOf("App", "Website", "Tool", "Project")

internal fun allProjects(page: CommunityPage): List<CommunityProject> =
    (listOfNotNull(page.top) + page.sections.flatMap { section -> section.rows.flatMap { it.projects } })
        .distinctBy { it.id }

internal fun availableKinds(projects: List<CommunityProject>): List<String> {
    val present = projects.map { it.kindLabel }.distinct()
    return KIND_ORDER.filter { it in present } + present.filter { it !in KIND_ORDER }
}

private fun searchTokens(query: String): List<String> = buildList {
    val token = StringBuilder()
    for (c in "$query ") {
        if (!c.isWhitespace()) {
            token.append(c)
        } else if (token.isNotEmpty()) {
            add(token.toString())
            token.clear()
        }
    }
}

internal fun filterAndSortProjects(
    projects: List<CommunityProject>,
    query: String,
    kind: String?,
    sort: CommunitySort,
    upvotesOf: (CommunityProject) -> UInt = { it.upvotes },
): List<CommunityProject> {
    val tokens = searchTokens(query.lowercase())
    val matches = projects.filter { project ->
        (kind == null || project.kindLabel == kind) && (tokens.isEmpty() || project.matches(tokens))
    }
    // Both sorts are stable, so ties keep the page's order.
    return when (sort) {
        CommunitySort.Default -> matches
        CommunitySort.MostUpvoted -> matches.sortedByDescending(upvotesOf)
        CommunitySort.Name -> matches.sortedBy { it.name.lowercase() }
    }
}

private fun CommunityProject.matches(tokens: List<String>): Boolean {
    val fields = listOf(name, description, maker, kindLabel, host).map { it.lowercase() }
    return tokens.all { token -> fields.any { token in it } }
}

/** Where the words of [query] appear in [text]: sorted, with overlapping and touching matches merged. */
internal fun findHighlightRanges(text: String, query: String): List<IntRange> {
    val found = searchTokens(query).distinct().flatMap { token ->
        // Searches `text` itself: lowercase() can change its length, which would shift the ranges.
        generateSequence(text.indexOf(token, ignoreCase = true)) { text.indexOf(token, it + 1, ignoreCase = true) }
            .takeWhile { it >= 0 }
            .map { it..<it + token.length }
            .toList()
    }
    return found.sortedBy { it.first }.fold(mutableListOf()) { merged, range ->
        val last = merged.lastOrNull()
        if (last != null && range.first <= last.last + 1) {
            merged[merged.lastIndex] = last.first..maxOf(last.last, range.last)
        } else {
            merged += range
        }
        merged
    }
}

/** [findHighlightRanges] for "by maker · host". The host only shows when the search matched it. */
internal fun makerHighlight(maker: String, host: String, query: String): Pair<String, List<IntRange>> {
    val by = "by "
    val byMaker = by + maker
    val makerRanges = findHighlightRanges(maker, query).shiftedBy(by.length)
    val hostRanges = findHighlightRanges(host, query)
    if (hostRanges.isEmpty()) return byMaker to makerRanges
    val beforeHost = "$byMaker · "
    return beforeHost + host to makerRanges + hostRanges.shiftedBy(beforeHost.length)
}

private fun List<IntRange>.shiftedBy(offset: Int): List<IntRange> = map { it.first + offset..it.last + offset }

internal fun highlightedText(text: AnnotatedString, ranges: List<IntRange>, color: Color, fontWeight: FontWeight): AnnotatedString =
    buildAnnotatedString {
        append(text)
        val style = SpanStyle(color = color, fontWeight = fontWeight)
        ranges.forEach { addStyle(style, it.first, it.last + 1) }
    }

/** The part of this range on a line that shows the characters from [lineStart] until [lineEnd], if any. */
internal fun IntRange.onLine(lineStart: Int, lineEnd: Int): IntRange? =
    (maxOf(first, lineStart)..minOf(last, lineEnd - 1)).takeUnless { it.isEmpty() }

/** [text] with every match of [query] on a rounded highlight. */
@Composable
internal fun HighlightedText(
    text: String,
    query: String,
    style: TextStyle,
    color: Color,
    modifier: Modifier = Modifier,
    highlightWeight: FontWeight = FontWeight.SemiBold,
    maxLines: Int = Int.MAX_VALUE,
) {
    val ranges = remember(text, query) { findHighlightRanges(text, query) }
    val plain = remember(text) { AnnotatedString(text) }
    HighlightedText(plain, ranges, style, color, modifier, highlightWeight, maxLines)
}

/** [text] with a rounded highlight behind each of [ranges]. */
@Composable
internal fun HighlightedText(
    text: AnnotatedString,
    ranges: List<IntRange>,
    style: TextStyle,
    color: Color,
    modifier: Modifier = Modifier,
    highlightWeight: FontWeight = FontWeight.SemiBold,
    maxLines: Int = Int.MAX_VALUE,
) {
    val scheme = MaterialTheme.colorScheme
    val highlightBg = scheme.tertiaryContainer
    val highlightFg = readableOn(highlightBg, scheme.onTertiaryContainer)
    val marked = remember(text, ranges, highlightFg, highlightWeight) { highlightedText(text, ranges, highlightFg, highlightWeight) }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    Text(
        marked,
        modifier.drawBehind { layout?.let { drawHighlights(it, ranges, highlightBg) } },
        style = style,
        color = color,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        onTextLayout = { layout = it },
    )
}

private fun DrawScope.drawHighlights(layout: TextLayoutResult, ranges: List<IntRange>, color: Color) {
    val textLength = layout.layoutInput.text.length
    val corner = CornerRadius(5.dp.toPx())
    val padX = 2.dp.toPx()
    // Around the letters, not the line box: tall lines would get tall pills, and wrapped ones would overlap.
    val letters = layout.layoutInput.style.fontSize.toPx() * LETTER_HEIGHT + 2 * 1.dp.toPx()
    for (range in ranges) {
        val shown = range.onLine(0, textLength) ?: continue
        val lastLine = layout.getLineForOffset(shown.last).coerceAtMost(layout.lineCount - 1)
        for (line in layout.getLineForOffset(shown.first)..lastLine) {
            // The visible end leaves out what the ellipsis replaced.
            val part = shown.onLine(layout.getLineStart(line), layout.getLineEnd(line, visibleEnd = true)) ?: continue
            // Boxes of characters: the position after a line's last character is already on the next line.
            val first = layout.getBoundingBox(part.first)
            val last = layout.getBoundingBox(part.last)
            val left = minOf(first.left, last.left) - padX
            val right = minOf(maxOf(first.right, last.right), size.width) + padX
            val lineTop = layout.getLineTop(line)
            val lineHeight = layout.getLineBottom(line) - lineTop
            val height = minOf(letters, lineHeight)
            drawRoundRect(color, Offset(left, lineTop + (lineHeight - height) / 2), Size(right - left, height), corner)
        }
    }
}

/** How tall a font's letters are, ascent to descent, for each unit of font size. */
private const val LETTER_HEIGHT = 1.2f

/** What the student searched for and picked, and the projects that leaves. */
@Stable
internal class CommunityBrowse(
    query: MutableState<String>,
    kind: MutableState<String?>,
    sort: MutableState<CommunitySort>,
    val projects: List<CommunityProject>,
    val listState: LazyListState,
    votes: CommunityVotes,
) {
    var query by query
        private set
    var kind by kind
        private set
    var sort by sort
        private set

    val kinds = availableKinds(projects)
    val results by derivedStateOf { filterAndSortProjects(projects, this.query, this.kind, this.sort, votes::countOf) }
    val isBrowsing: Boolean
        get() = projects.isNotEmpty() && (query.isNotBlank() || kind != null || sort != CommunitySort.Default)

    fun search(text: String) = change { query = text }
    fun pickKind(picked: String?) = change { kind = picked.takeIf { it != kind } }
    fun toggleSort(picked: CommunitySort) = change { sort = if (sort == picked) CommunitySort.Default else picked }
    fun reset() = change {
        query = ""
        kind = null
        sort = CommunitySort.Default
    }

    // The list's first item is swapped when browsing starts or ends, so its scroll offset no longer
    // fits. The controls stay pinned over scrolled results, and new results start from the best match.
    private inline fun change(block: () -> Unit) {
        val before = isBrowsing
        block()
        if (before || isBrowsing) listState.requestScrollToItem(0)
    }
}

@Composable
internal fun rememberCommunityBrowse(page: CommunityPage?, votes: CommunityVotes): CommunityBrowse {
    val query = rememberSaveable { mutableStateOf("") }
    val kind = rememberSaveable { mutableStateOf<String?>(null) }
    val sort = rememberSaveable { mutableStateOf(CommunitySort.Default) }
    val listState = rememberLazyListState()
    val browse = remember(page, votes, listState) {
        CommunityBrowse(query, kind, sort, page?.let(::allProjects).orEmpty(), listState, votes)
    }
    LaunchedEffect(browse) {
        // An empty list may just not have loaded yet, so it keeps a restored pick.
        if (browse.projects.isNotEmpty() && browse.kind !in browse.kinds) browse.pickKind(null)
    }
    return browse
}

/** Space between the items of the community list. */
internal val COMMUNITY_SPACING = 10.dp

/**
 * The search and filters, pinned while browsing and scrolling with the page otherwise.
 * [inset] is the space above them.
 */
internal fun LazyListScope.browseHeader(browse: CommunityBrowse, inset: Dp) {
    // A sticky header in both states: item() nests its content differently, so swapping between the
    // two would rebuild the search field and drop the keyboard even with the same key.
    stickyHeader(key = "browse") { BrowseHeader(browse, inset) }
    if (!browse.isBrowsing) {
        // The next sticky header pushes the last one away: an empty one right below never lets it pin.
        stickyHeader(key = "browse:unpin") { Spacer(Modifier) }
    }
}

@Composable
private fun BrowseHeader(browse: CommunityBrowse, inset: Dp) {
    val scheme = MaterialTheme.colorScheme
    val listState = browse.listState
    val scrolled by remember(listState) {
        derivedStateOf { listState.firstVisibleItemIndex > 0 || listState.firstVisibleItemScrollOffset > 0 }
    }
    val pinned = browse.isBrowsing
    // The same modifiers in both states, with other values: taking the padding away instead of
    // setting it to zero leaves the controls drawn where the padding had put them.
    Box(
        Modifier
            .fillMaxWidth()
            .background(if (pinned) scheme.background else Color.Transparent)
            .takeBackBelow(if (pinned) 0.dp else COMMUNITY_SPACING),
    ) {
        BrowseControls(browse, Modifier.align(Alignment.TopCenter).padding(top = inset))
        if (pinned && scrolled) {
            HorizontalDivider(Modifier.align(Alignment.BottomCenter), color = scheme.outlineVariant.copy(alpha = 0.6f))
        }
    }
}

/** Takes back [space], the list spacing that the empty header below the controls adds. */
private fun Modifier.takeBackBelow(space: Dp) = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints)
    layout(placeable.width, (placeable.height - space.roundToPx()).coerceAtLeast(0)) { placeable.place(0, 0) }
}

@Composable
internal fun BrowseControls(browse: CommunityBrowse, modifier: Modifier = Modifier) {
    Column(modifier.widthIn(max = 640.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        CommunitySearchBar(browse.query, browse::search, Modifier.padding(horizontal = 14.dp))
        LazyRow(
            Modifier.fillMaxWidth().testTag("community.filters"),
            contentPadding = PaddingValues(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (browse.kinds.size > 1) {
                item(key = "all") {
                    ChoiceChip(browse.kind == null, { browse.pickKind(null) }, "All", Modifier.testTag("community.filter.all"))
                }
                items(browse.kinds, key = { "kind:$it" }) { kind ->
                    val (label, icon) = kindChip(kind)
                    ChoiceChip(
                        selected = browse.kind == kind,
                        onClick = { browse.pickKind(kind) },
                        label = label,
                        modifier = Modifier.testTag("community.filter.${kind.lowercase()}"),
                        icon = icon,
                    )
                }
                item(key = "divider") {
                    VerticalDivider(Modifier.height(20.dp), color = MaterialTheme.colorScheme.outlineVariant)
                }
            }
            item(key = "sort:upvotes") {
                ChoiceChip(
                    selected = browse.sort == CommunitySort.MostUpvoted,
                    onClick = { browse.toggleSort(CommunitySort.MostUpvoted) },
                    label = "Most upvoted",
                    modifier = Modifier.testTag("community.sort.upvotes"),
                    icon = Lucide.ArrowUp,
                )
            }
            item(key = "sort:name") {
                ChoiceChip(
                    selected = browse.sort == CommunitySort.Name,
                    onClick = { browse.toggleSort(CommunitySort.Name) },
                    label = "A–Z",
                    modifier = Modifier.testTag("community.sort.name"),
                    icon = Lucide.ArrowUpDown,
                )
            }
        }
    }
}

private fun kindChip(kind: String): Pair<String, ImageVector> = when (kind) {
    "App" -> "Apps" to Lucide.Smartphone
    "Website" -> "Websites" to Lucide.Globe
    "Tool" -> "Tools" to Lucide.Wrench
    "Project" -> "Other" to Lucide.Shapes
    else -> kind to Lucide.Shapes
}

@Composable
private fun CommunitySearchBar(query: String, onQuery: (String) -> Unit, modifier: Modifier = Modifier) {
    val fill = MaterialTheme.colorScheme.surfaceContainerHigh
    TextField(
        rememberSyncedTextFieldState(query, onQuery),
        modifier.fillMaxWidth().testTag("community.search"),
        placeholder = { Text("Search projects, makers…") },
        leadingIcon = { Icon(Lucide.Search, null, Modifier.size(18.dp)) },
        trailingIcon = {
            if (query.isNotEmpty()) {
                IconAction(Lucide.X, { onQuery("") }, "Clear search", Modifier.testTag("community.search.clear"))
            }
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

internal fun LazyListScope.browseResultItems(
    browse: CommunityBrowse,
    votes: CommunityVotes,
    onDetails: (CommunityProject) -> Unit,
    onOpen: (CommunityProject) -> Unit,
) {
    item(key = "browse:count") {
        CenteredRow {
            Row(Modifier.fillMaxWidth().padding(start = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                val count = browse.results.size
                Text(
                    if (count == 1) "1 project" else "$count projects",
                    Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite }.testTag("community.browse.count"),
                    style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Button(
                    onPress = browse::reset,
                    modifier = Modifier.testTag("community.browse.clear"),
                    variant = ButtonVariant.Ghost,
                    size = ButtonSize.Sm,
                ) {
                    Text("Reset")
                }
            }
        }
    }
    if (browse.results.isEmpty()) {
        item(key = "browse:empty") {
            Box(Modifier.fillMaxWidth().testTag("community.browse.empty"), Alignment.Center) {
                EmptyView(
                    icon = Lucide.Search,
                    title = "No projects found",
                    message = "Try another word or clear your filters.",
                    action = { Button(browse::reset, variant = ButtonVariant.Tonal) { Text("Clear filters") } },
                )
            }
        }
    }
    items(browse.results, key = { "card:${it.id}" }) { project ->
        CenteredRow(Modifier.animateItem()) {
            WideCard(
                project = project,
                votes = votes,
                onDetails = { onDetails(project) },
                onOpen = { onOpen(project) },
                highlightQuery = browse.query,
            )
        }
    }
}
