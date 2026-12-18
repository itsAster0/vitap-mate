// An icon is a name in a script, so a table of them has to import most of what it lists.
@file:Suppress("WildcardImport")

package vitapmate.ui

import androidx.compose.animation.core.EaseOutCubic
import androidx.compose.animation.core.tween
import androidx.compose.foundation.horizontalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearWavyProgressIndicator
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.toShape
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.takeOrElse
import androidx.compose.ui.layout.layout
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import vitapmate.ui.system.BadgeRole
import vitapmate.ui.system.SurfaceRole
import kotlin.math.roundToInt
import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.interaction.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.pager.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.*
import kotlin.math.abs
import kotlin.math.round
import kotlin.math.roundToLong
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import vitapmate.core.BoxFill
import vitapmate.core.BoxShape
import vitapmate.core.ButtonStyle
import vitapmate.core.Joined
import vitapmate.core.TextWeight
import vitapmate.core.UiBox
import vitapmate.core.ChartKind
import vitapmate.core.Corner
import vitapmate.core.CourseKind
import vitapmate.core.FacultyMember
import vitapmate.core.Gap
import vitapmate.core.HeroMood
import vitapmate.core.IconButtonStyle
import vitapmate.core.InputKind
import vitapmate.core.NativeSlotKind
import vitapmate.core.PageActivity
import vitapmate.core.Problem
import vitapmate.core.ProblemKind
import vitapmate.core.ScriptPagePhase
import vitapmate.core.ScriptPageStatus
import vitapmate.core.TextStyle as ScriptTextStyle
import vitapmate.core.Tone as ScriptTone
import vitapmate.core.UiAction
import vitapmate.core.UiAlign
import vitapmate.core.UiEvent
import vitapmate.core.UiNodeKind
import vitapmate.core.UiPad
import vitapmate.core.UiPhase
import vitapmate.core.UiSlot
import vitapmate.data.PageState
import vitapmate.data.ScrollPosition
import vitapmate.data.ScrollPositions
import vitapmate.data.UiElement
import vitapmate.data.UiTreeState
import vitapmate.data.coreFlow
import vitapmate.data.istDay
import vitapmate.data.istMinute
import vitapmate.data.orNull
import vitapmate.ui.system.ActionPhase
import vitapmate.ui.system.IconActionKind
import vitapmate.ui.system.isReducedMotion

/** A page may place its script actions in the shell bar. Full-screen pages draw them inline. */
class ScriptToolbar {
    internal var actions by mutableStateOf<(@Composable () -> Unit)?>(null)

    @Composable
    fun Content() {
        actions?.invoke()
    }
}

val LocalScriptToolbar = compositionLocalOf<ScriptToolbar?> { null }

/** What the nodes of one screen share. */
@Stable
private class ScriptHost(
    val screenId: String,
    val send: (UiEvent) -> Unit,
    val semesterPicker: @Composable () -> Unit,
    val scroll: ScrollPositions,
) {
    /** The pagers on screen by key, for the choices and week strips that follow their swipe. */
    val pagers = mutableStateMapOf<String, LinkedPager>()

    fun press(action: UiAction?): (() -> Unit)? = action?.let { { send(UiEvent.Action(it)) } }
}

@Stable
private class LinkedPager(val state: PagerState, val pages: List<String>) {
    val shown: String? get() = pages.getOrNull(state.targetPage)

    val position: Float get() = state.currentPage + state.currentPageOffsetFraction

    suspend fun show(page: String) {
        val to = pages.indexOf(page)
        if (to >= 0) state.animateScrollToPage(to)
    }
}

/** Where a node is drawn, which a script does not say. */
@Immutable
private data class Place(
    /** Something around it keeps it off the screen's edge. */
    val inset: Boolean = false,
    /** Something around it scrolls, so nothing in it may. */
    val scrolls: Boolean = false,
    /** On a card, where a block needs another fill to show. */
    val onCard: Boolean = false,
    /** As wide as what is in it: the end of a row, or a centred column. */
    val hugs: Boolean = false,
)

private val LocalScript = staticCompositionLocalOf<ScriptHost> { error("no script screen") }

private val LocalPlace = compositionLocalOf { Place() }

/** The fill behind what is drawn: what an `ink` frame writes in, and a bar's halo. */
private val LocalFill = compositionLocalOf { Color.Unspecified }

/** The shape a frame takes in its place in a joined row or column, when it names none. */
private val LocalJoin = compositionLocalOf<Shape?> { null }

/** The pages the screen follows, as of the frame drawn: only a `Page` reads them. */
private val LocalPageStatuses = compositionLocalOf { emptyMap<String, ScriptPageStatus>() }

/** False on the pages of a pager beside the one shown. */
private val LocalOnPage = compositionLocalOf { true }

/**
 * Draws a scripted screen's [tree] with the app's own components. [onEvent] gets what the student
 * does; [semesterPicker] fills the slot of that name, which is the shell's. Every sibling is keyed
 * by its node's key, so its scroll, focus and animations follow it; [scroll] keeps where lists were
 * over a reload, when the tree starts again.
 */
@Composable
fun ScriptRenderer(
    tree: UiTreeState,
    screenId: String,
    onEvent: (UiEvent) -> Unit,
    modifier: Modifier = Modifier,
    scroll: ScrollPositions = remember(screenId) { ScrollPositions() },
    semesterPicker: @Composable () -> Unit = {},
) {
    val root = tree.root ?: return
    val event by rememberUpdatedState(onEvent)
    val picker by rememberUpdatedState(semesterPicker)
    val host = remember(screenId, scroll) { ScriptHost(screenId, { event(it) }, { picker() }, scroll) }
    CompositionLocalProvider(LocalScript provides host, LocalPageStatuses provides tree.pageStatuses) { Node(root, modifier.fillMaxSize()) }
}

/** What a scripted page shows while it loads: nothing for a moment, as most are there at once, then a skeleton. */
@Composable
fun ScriptSkeleton(modifier: Modifier = Modifier) {
    var late by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        delay(Motion.SLOW.toLong())
        late = true
    }
    AnimatedVisibility(late, modifier, enter = fadeIn(MaterialTheme.motionScheme.defaultEffectsSpec())) {
        SkeletonList(Modifier.padding(Space.page))
    }
}

@Composable
private fun Node(element: UiElement, modifier: Modifier = Modifier) {
    val host = LocalScript.current
    val key = element.node.key
    val kind = element.node.kind
    val place = LocalPlace.current
    val tag = "${host.screenId}.${key.ifEmpty { element.id.toString() }}"
    val tagged = if (key.isEmpty()) modifier else modifier.testTag(tag)
    val pad = element.node.pad
    val join = LocalJoin.current
    val draw: @Composable (Modifier) -> Unit = { m ->
        CompositionLocalProvider(LocalJoin provides null) {
            when (val frame = element.node.frame) {
                null -> Draw(element, kind, m, tag, host)
                else -> Framed(frame, m, join, host, hug = frame.center || kind.hugsContent || LocalPlace.current.hugs) { Draw(element, kind, it, tag, host) }
            }
        }
    }
    if (pad != null && kind !is UiNodeKind.LazyList) {
        // The script's own room replaces the inset, so the node sits where a native screen puts it.
        At(place.copy(inset = true)) { draw(tagged.padding(pad.values)) }
    } else if (place.inset || kind.placesItsOwn) {
        draw(tagged)
    } else {
        At(place.copy(inset = true)) { draw(tagged.padding(start = Space.sm, top = Space.xs, end = Space.sm)) }
    }
}

/**
 * [frame]'s box around what [content] draws: its fill, shape, size, inset and press. What is in
 * it is written in the fill's ink, and an `ink` fill turns the colours around it over.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Framed(frame: UiBox, modifier: Modifier, join: Shape?, host: ScriptHost, hug: Boolean, content: @Composable (Modifier) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val design = AppTheme.design
    val around = LocalContentColor.current
    val behind = LocalFill.current.takeOrElse { scheme.surface }
    val tone = frame.tone?.tone()
    val (fill, ink) = when {
        tone != null && frame.solid -> tone.base to scheme.surface
        tone != null -> tone.subtle to tone.onSubtle
        else -> when (frame.fill) {
            null -> Color.Transparent to around
            BoxFill.CARD -> AppTheme.colors.card to scheme.onSurface
            BoxFill.SURFACE -> scheme.surface to scheme.onSurface
            BoxFill.LOW -> scheme.surfaceContainerLow to scheme.onSurface
            BoxFill.CONTAINER -> scheme.surfaceContainer to scheme.onSurface
            BoxFill.HIGH -> scheme.surfaceContainerHigh to scheme.onSurface
            BoxFill.HIGHEST -> scheme.surfaceContainerHighest to scheme.onSurface
            BoxFill.VEIL -> around.copy(alpha = 0.12f) to around
            BoxFill.INK -> around to behind
            BoxFill.ACCENT -> AppTheme.tones.accent to AppTheme.tones.onAccent
            BoxFill.TONAL -> scheme.secondaryContainer to scheme.onSecondaryContainer
            BoxFill.FADED -> scheme.onSurface.copy(alpha = 0.1f) to scheme.onSurface.copy(alpha = 0.38f)
        }
    }
    val shape = frame.shape?.shape() ?: join ?: if (fill.alpha > 0f) design.surface.containerShape(SurfaceRole.Card, AppTheme.shapes.large) else RectangleShape
    val press = host.press(frame.onPress)
    val sized = modifier
        .then(frame.width?.let { Modifier.width(it.dp) } ?: Modifier)
        .then(frame.height?.let { Modifier.height(it.dp) } ?: Modifier)
        .then(frame.minHeight?.let { Modifier.heightIn(min = it.dp) } ?: Modifier)
        .then(if (press == null) Modifier else Modifier.clip(shape).clickable(onClickLabel = frame.label, role = Role.Button, onClick = press))
    design.surface.Container(
        if (frame.fill == BoxFill.CARD) SurfaceRole.Card else SurfaceRole.Panel,
        sized,
        shape,
        fill,
        // An open slot's outline, a little faded so the filled ones lead.
        frame.border?.tone()?.base?.copy(alpha = 0.55f),
        null,
        frame.inset?.values ?: PaddingValues(0.dp),
    ) {
        CompositionLocalProvider(LocalContentColor provides ink, LocalFill provides if (fill.alpha >= 1f) fill else behind) {
            val inner = if (frame.center) Modifier.align(Alignment.Center) else Modifier
            content(if (hug) inner else inner.fillMaxWidth())
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun BoxShape.shape(): Shape = with(AppTheme.shapes) {
    when (this@shape) {
        BoxShape.PILL -> pill
        BoxShape.SMALL -> small
        BoxShape.MEDIUM -> medium
        BoxShape.LARGE -> large
        BoxShape.LARGE_INCREASED -> largeIncreased
        BoxShape.EXTRA_LARGE -> extraLarge
        BoxShape.EXTRA_LARGE_INCREASED -> extraLargeIncreased
        BoxShape.TILE -> tile
        BoxShape.CARD -> card
        BoxShape.DIALOG -> dialog
        BoxShape.COOKIE -> MaterialShapes.Cookie9Sided.toShape()
        BoxShape.HERO_BADGE -> AppTheme.design.surface.badgeShape(BadgeRole.Hero, 0)
        BoxShape.ICON_BADGE -> AppTheme.design.surface.badgeShape(BadgeRole.Icon, 3)
    }
}

/** The shape of child [i] of [count] in a [joined] group. */
@Composable
private fun Joined.at(i: Int, count: Int, vertical: Boolean): Shape =
    connected(i, count, AppTheme.shapes.cornerRadius(outer.dp), AppTheme.shapes.cornerRadius(inner.dp), vertical)

private val UiPad.values: PaddingValues get() = PaddingValues(start.dp, top.dp, end.dp, bottom.dp)

@Composable
private fun At(place: Place, content: @Composable () -> Unit) = CompositionLocalProvider(LocalPlace provides place, content = content)

/** Keeps itself or its children off the screen's edge, or has nothing at the edge. */
private val UiNodeKind.placesItsOwn: Boolean
    get() = when (this) {
        is UiNodeKind.WeekStrip, is UiNodeKind.TimeGrid, is UiNodeKind.Page, is UiNodeKind.Column, is UiNodeKind.LazyList, is UiNodeKind.Pager, is UiNodeKind.Reveal,
        is UiNodeKind.ListGroup, is UiNodeKind.NativeSlot, is UiNodeKind.Sheet,
        -> true
        else -> false
    }

/** Looks wrong stretched over a column. */
private val UiNodeKind.hugsContent: Boolean
    get() = when (this) {
        is UiNodeKind.Medallion, is UiNodeKind.RingLabel, is UiNodeKind.Icon, is UiNodeKind.Badge, is UiNodeKind.KindChip, is UiNodeKind.ChoiceChip,
        is UiNodeKind.IconButton, is UiNodeKind.Toggle, is UiNodeKind.Pips, is UiNodeKind.Countdown, is UiNodeKind.UpdatedLine,
        -> true
        is UiNodeKind.Button -> small
        else -> false
    }

/** Scrolls by itself, or wants all the height there is. */
private val UiElement.fillsHeight: Boolean
    get() = node.grow || node.kind is UiNodeKind.LazyList || (node.kind is UiNodeKind.Column && children.any { it.fillsHeight })

private fun UiElement.keyAt(index: Int): String = node.key.ifEmpty { "#$index" }

private val UiElement.content: List<UiElement> get() = slot(UiSlot.CONTENT)

/** The nodes of [slot] as a composable slot, null when there are none. */
private fun UiElement.slotOrNull(slot: UiSlot): (@Composable () -> Unit)? {
    val nodes = slot(slot).ifEmpty { return null }
    return { At(LocalPlace.current.copy(inset = true, hugs = slot != UiSlot.BELOW)) { nodes.forEachIndexed { i, node -> key(node.keyAt(i)) { Node(node) } } } }
}

@Composable
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
private fun Draw(element: UiElement, kind: UiNodeKind, modifier: Modifier, tag: String, host: ScriptHost) {
    when (kind) {
        is UiNodeKind.Page -> ScriptPage(element, kind, modifier, tag)
        is UiNodeKind.LazyList -> ScriptList(element, kind, modifier, tag)
        is UiNodeKind.Column -> ScriptColumn(element, kind, modifier.labelled(kind.label))
        is UiNodeKind.Row -> ScriptRow(element, kind, modifier.labelled(kind.label))
        is UiNodeKind.Pager -> ScriptPager(element, kind, modifier, host)
        is UiNodeKind.Reveal -> ScriptReveal(element, kind, modifier)
        is UiNodeKind.SectionCard -> {
            val press = host.press(kind.onPress)
            SectionCard(
                (if (press == null) modifier else modifier.tappable(press, kind.title, Role.Button, pressedScale = 0.99f)).labelled(kind.label),
                kind.title,
                kind.subtitle,
                element.slotOrNull(UiSlot.TRAILING),
            ) { At(LocalPlace.current.copy(onCard = true, hugs = false)) { Stack(element.content) } }
        }
        is UiNodeKind.SectionHeader -> SectionHeader(kind.title, modifier, element.slotOrNull(UiSlot.TRAILING))
        is UiNodeKind.ListGroup -> ListGroup(kind.title, modifier, kind.footer, kind.titleEnd) {
            At(LocalPlace.current.copy(inset = true, onCard = true, hugs = false)) {
                element.content.forEachIndexed { i, child ->
                    key(child.keyAt(i)) {
                        if (child.node.kind is UiNodeKind.GroupItem) Node(child) else GroupSegment { Node(child) }
                    }
                }
            }
        }

        is UiNodeKind.Text -> ScriptText(kind, modifier)
        is UiNodeKind.Icon -> if (kind.circle) {
            Box(modifier.described(kind.label)) { IconCircle(scriptIcon(kind.icon), (kind.tone ?: ScriptTone.NEUTRAL).tone()) }
        } else {
            Icon(scriptIcon(kind.icon), kind.label, modifier.size((kind.size ?: 16.0).dp), tint = kind.tone.textColor())
        }
        is UiNodeKind.Badge -> if (kind.status) {
            val shape = when (kind.tone) {
                ScriptTone.NEUTRAL -> StatusShape.Circle
                ScriptTone.WARNING -> StatusShape.Sun
                ScriptTone.DANGER -> StatusShape.Burst
                else -> StatusShape.Cookie
            }
            StatusBadge(shape, kind.label, kind.tone.tone(), kind.solid, modifier)
        } else if (kind.inverse) {
            val around = LocalContentColor.current
            val behind = LocalFill.current.takeOrElse { MaterialTheme.colorScheme.surface }
            StatusChip(kind.label, Tone(behind, around, behind), modifier, kind.icon?.let(::scriptIcon))
        } else if (kind.chip) {
            StatusChip(kind.label, kind.tone.tone(), modifier, kind.icon?.let(::scriptIcon), kind.solid)
        } else {
            ToneBadge(kind.label, modifier, kind.tone.tone(), kind.icon?.let(::scriptIcon), kind.solid)
        }
        is UiNodeKind.KindChip -> KindChip(kind.course == CourseKind.LAB, modifier, kind.fill?.color(), project = kind.course == CourseKind.PROJECT)
        is UiNodeKind.StatTile -> StatTile(kind.value, kind.label, modifier, kind.tone?.tone(), kind.icon?.let(::scriptIcon))
        is UiNodeKind.Tile -> Tile(
            kind.title, tag, scriptIcon(kind.icon), AppTheme.shapes.tile, kind.text, kind.primary, modifier, host.press(kind.onPress),
        )
        is UiNodeKind.GroupItem -> ScriptGroupItem(element, kind, modifier, tag, host)
        is UiNodeKind.InfoRow -> ScriptInfoRow(kind, modifier, host)
        is UiNodeKind.Callout -> Callout(scriptIcon(kind.icon), kind.tone.tone(), kind.text, modifier, kind.title) { element.slotOrNull(UiSlot.BELOW)?.invoke() }
        is UiNodeKind.Hero -> ScriptHero(element, kind, modifier)
        is UiNodeKind.EmptyState -> EmptyState(scriptIcon(kind.icon), kind.title, modifier, kind.message, element.slotOrNull(UiSlot.BELOW))
        is UiNodeKind.UpdatedLine -> when (val at = kind.updatedAt) {
            null -> UpdatedFooter(modifier)
            else -> UpdatedLine(at, kind.refreshing, modifier)
        }

        is UiNodeKind.Button -> ScriptButton(kind, modifier, host)
        is UiNodeKind.IconButton -> {
            val style = when (kind.style) {
                IconButtonStyle.PLAIN -> IconActionKind.Plain
                IconButtonStyle.TONAL -> IconActionKind.Tonal
                IconButtonStyle.OUTLINE -> IconActionKind.Outline
                IconButtonStyle.FILLED -> IconActionKind.Filled
            }
            val press = host.press(kind.onPress).takeUnless { kind.disabled }
            if (kind.large) {
                IconAction(press, kind.label, modifier, style) { TurningIcon(scriptIcon(kind.icon)) }
            } else {
                IconAction(scriptIcon(kind.icon), press, kind.label, modifier, style)
            }
        }
        is UiNodeKind.ChoiceChip -> ChoiceChip(
            kind.selected, { host.send(UiEvent.Action(kind.onPress)) }, kind.label, modifier, kind.icon?.let(::scriptIcon), !kind.disabled,
        )
        is UiNodeKind.ConnectedChoice -> ScriptChoice(kind, modifier, tag, host)
        is UiNodeKind.Toggle -> AppSwitch(kind.on, { host.send(UiEvent.Toggle(kind.onChange, it)) }, modifier.described(kind.label), !kind.disabled)
        is UiNodeKind.Slider -> ScriptSlider(kind, modifier, host)
        is UiNodeKind.Stepper -> Stepper(
            kind.label, kind.value, { host.send(UiEvent.Number(kind.onChange, it.toDouble())) }, tag, modifier, kind.min, kind.max,
        )
        is UiNodeKind.TextField -> ScriptTextField(kind, modifier, host)
        is UiNodeKind.DayPicker -> ScriptDayPicker(kind, modifier, tag, host)

        is UiNodeKind.Sheet -> ScriptSheet(element, kind, tag, host)
        is UiNodeKind.NativeSlot -> NativeSlot(kind, modifier, host)

        is UiNodeKind.ProgressBar -> ScriptProgress(kind, modifier.described(kind.label))
        is UiNodeKind.Pips -> Pips(kind.filled.toInt(), kind.total.toInt(), modifier)
        is UiNodeKind.SpanBar -> ScriptSpanBar(kind, modifier)
        is UiNodeKind.MonthGrid -> ScriptMonthGrid(kind, modifier, tag, host)
        is UiNodeKind.WeekStrip -> ScriptWeekStrip(kind, modifier, tag, host)
        is UiNodeKind.Countdown -> Countdown(kind.atMs, kind.ends, modifier) { host.press(kind.onReached)?.invoke() }
        is UiNodeKind.MetricStrip -> Row(modifier.fillMaxWidth().height(IntrinsicSize.Min), Arrangement.spacedBy(2.dp)) {
            val scheme = MaterialTheme.colorScheme
            kind.metrics.forEachIndexed { i, metric ->
                val shape = connected(i, kind.metrics.size, AppTheme.shapes.cornerRadius(16.dp), AppTheme.shapes.cornerRadius(6.dp))
                Column(
                    Modifier.weight(1f).fillMaxHeight().background(scheme.surfaceContainer, shape).padding(horizontal = Space.xs, vertical = Space.sm),
                    verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    if (metric.value.isNotEmpty()) Text(metric.value, style = MaterialTheme.typography.titleSmallEmphasized.nums(), color = scheme.onSurface, maxLines = 1)
                    Text(metric.key, style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        is UiNodeKind.TimelineGap -> TimelineGap(kind, modifier)
        is UiNodeKind.FactGrid -> FactGrid(element.content, kind.splitLast, modifier, host)
        is UiNodeKind.TimeGrid -> TimeGrid(kind.columns, modifier) { host.send(UiEvent.Action(it.onPress)) }
        is UiNodeKind.TimelineRow -> TimelineRow(kind, modifier, { host.send(UiEvent.Action(kind.block.onPress)) }, element.slotOrNull(UiSlot.CONTENT))
        is UiNodeKind.Ring -> {
            val tone = kind.tone.tone()
            CircularProgressIndicator(
                { kind.value.toFloat().coerceIn(0f, 1f) }, modifier.size((kind.size ?: 32.0).dp), tone.base, (kind.stroke ?: 4.0).dp,
                if (kind.grey) MaterialTheme.colorScheme.surfaceContainerHighest else tone.subtle,
            )
        }
        is UiNodeKind.DayGrid -> DayGrid(kind.first, kind.cells, kind.pick, kind.square, modifier) { cell -> host.press(cell.onPress) }
        is UiNodeKind.Divider -> HorizontalDivider(modifier, color = if (kind.faint) MaterialTheme.colorScheme.surfaceContainerHigh else MaterialTheme.colorScheme.outlineVariant)
        is UiNodeKind.Panel -> {
            val tone = kind.tone?.tone()
            val fill = if (kind.solid) tone?.base else tone?.subtle
            val ink = if (kind.solid) MaterialTheme.colorScheme.surface else tone?.onSubtle
            val press = host.press(kind.onPress)
            Column(
                modifier.fillMaxWidth().clip(
                    when (kind.corner) {
                        Corner.LARGE -> AppTheme.shapes.large
                        Corner.EXTRA_LARGE -> AppTheme.shapes.extraLarge
                        Corner.EXTRA_LARGE_INCREASED, null -> AppTheme.shapes.extraLargeIncreased
                    },
                ).background(fill ?: if (kind.raised) MaterialTheme.colorScheme.surfaceContainerHigh else AppTheme.colors.card)
                    .then(if (press == null) Modifier else Modifier.clickable(onClick = press)).padding(if (tone == null || kind.gap == Gap.SM) Space.lg else 20.dp),
                Arrangement.spacedBy(kind.gap.dp),
            ) {
                CompositionLocalProvider(LocalContentColor provides (ink ?: MaterialTheme.colorScheme.onSurface)) {
                    At(LocalPlace.current.copy(inset = true, onCard = true, hugs = false)) { this@Column.Stack(element.content) }
                }
            }
        }
        is UiNodeKind.Medallion -> {
            val tone = kind.tone?.tone()
            val around = LocalContentColor.current
            val fill = tone?.subtle ?: if (kind.fill == BoxFill.INK) around else kind.fill?.color() ?: MaterialTheme.colorScheme.surface
            val ink = tone?.onSubtle ?: if (kind.fill == BoxFill.INK) LocalFill.current.takeOrElse { MaterialTheme.colorScheme.surface } else around
            // A caption is the secondary ink: the theme's own on a plain card, else the ink a little faded.
            val caption = if (tone != null || around == MaterialTheme.colorScheme.onSurface) MaterialTheme.colorScheme.onSurfaceVariant else around.copy(alpha = 0.82f)
            Medallion(kind.value, kind.caption, fill, ink, if (tone != null) 80.dp else if (kind.large) 92.dp else 84.dp, caption, modifier, kind.label)
        }
        is UiNodeKind.RingLabel -> {
            val tone = kind.tone.tone()
            if (kind.centered) {
                Box(modifier, contentAlignment = Alignment.Center) {
                    CircularProgressIndicator({ kind.value.toFloat().coerceIn(0f, 1f) }, Modifier.size(60.dp), tone.base, 5.dp, MaterialTheme.colorScheme.surfaceContainerHighest)
                    Text(kind.label, style = MaterialTheme.typography.labelLargeEmphasized.nums(), color = tone.onSubtle)
                }
            } else Row(
                (if (kind.backed) modifier.background(MaterialTheme.colorScheme.surface, AppTheme.shapes.pill).padding(start = 6.dp, end = 9.dp, top = 3.dp, bottom = 3.dp) else modifier)
                    .then(kind.said?.let { said -> Modifier.clearAndSetSemantics { contentDescription = said } } ?: Modifier),
                horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                CircularProgressIndicator({ kind.value.toFloat().coerceIn(0f, 1f) }, Modifier.size(14.dp), tone.base, 2.5.dp, tone.subtle, gapSize = 0.dp)
                Text(kind.label, style = MaterialTheme.typography.labelMediumEmphasized.nums(), color = tone.onSubtle)
                kind.hint?.let { Text(it, style = MaterialTheme.typography.labelSmall.nums(), color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
        }
        is UiNodeKind.Spacer -> Spacer(modifier.size(kind.size.dp))
        is UiNodeKind.Chart -> ScriptChart(kind, modifier)
        is UiNodeKind.Draw -> ScriptDrawing(kind, modifier, host)
    }
}

// Structure and paging -------------------------------------------------------------------------------

/** [children] one under another; each as wide as the column, unless its parent [hugs][Place.hugs] them. */
@Composable
private fun ColumnScope.Stack(children: List<UiElement>, joined: Joined? = null) {
    val hugs = LocalPlace.current.hugs
    children.forEachIndexed { i, child ->
        key(child.keyAt(i)) {
            val modifier = if (child.node.grow) Modifier.weight(child.share) else Modifier
            CompositionLocalProvider(LocalJoin provides joined?.at(i, children.size, vertical = true)) {
                Node(child, if (hugs || child.node.kind.hugsContent) modifier else modifier.fillMaxWidth())
            }
        }
    }
}

/** A growing child's share of the room its siblings leave. */
private val UiElement.share: Float get() = node.share?.toFloat() ?: 1f

@Composable
private fun ScriptColumn(element: UiElement, kind: UiNodeKind.Column, modifier: Modifier) {
    val place = LocalPlace.current
    Column(
        modifier,
        Arrangement.spacedBy(kind.space?.dp ?: kind.gap.dp),
        when (kind.align) {
            UiAlign.START -> Alignment.Start
            UiAlign.CENTER -> Alignment.CenterHorizontally
            UiAlign.END -> Alignment.End
        },
    ) { At(place.copy(hugs = place.hugs || kind.align != UiAlign.START)) { Stack(element.content, kind.joined) } }
}

@Composable
private fun ScriptRow(element: UiElement, kind: UiNodeKind.Row, modifier: Modifier) {
    val place = LocalPlace.current
    val children = element.content
    val gap = Arrangement.spacedBy(kind.space?.dp ?: kind.gap.dp)
    val align = when (kind.align) {
        UiAlign.START -> Alignment.Top
        UiAlign.CENTER -> Alignment.CenterVertically
        UiAlign.END -> Alignment.Bottom
    }
    // The room a growing child gets is its own to fill; the others are as wide as what is in them.
    val joined = kind.joined
    val cell: @Composable (Int, UiElement, Modifier) -> Unit = { i, child, weight ->
        key(child.keyAt(i)) {
            CompositionLocalProvider(LocalJoin provides joined?.at(i, children.size, vertical = false)) {
                At(place.copy(inset = true, hugs = !child.node.grow)) { Node(child, if (child.node.grow) weight else Modifier) }
            }
        }
    }
    if (kind.scrolls) {
        Row(modifier.horizontalScroll(rememberScrollState()), gap, align) { children.forEachIndexed { i, child -> cell(i, child, Modifier) } }
        return
    }
    if (kind.wrap) {
        FlowRow(modifier, gap, gap, align) { children.forEachIndexed { i, child -> cell(i, child, Modifier.weight(child.share)) } }
        return
    }
    // Tiles side by side, and the parts of a joined group, are as high as the highest.
    val tiles = children.isNotEmpty() && children.all { it.node.kind is UiNodeKind.Tile || it.node.kind is UiNodeKind.StatTile }
    val even = tiles || joined != null
    Row(if (even) modifier.height(IntrinsicSize.Max) else modifier, gap, align) {
        children.forEachIndexed { i, child -> cell(i, child, if (even) Modifier.weight(child.share).fillMaxHeight() else Modifier.weight(child.share)) }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ScriptList(element: UiElement, kind: UiNodeKind.LazyList, modifier: Modifier, tag: String) {
    val place = LocalPlace.current
    val rows = element.content
    if (place.scrolls) {
        // A list in something that scrolls has no height to scroll in.
        Column(modifier, Arrangement.spacedBy(kind.gap.dp)) { Stack(rows) }
        return
    }
    val scroll = LocalScript.current.scroll
    val state = rememberLazyListState(scroll[tag].index, scroll[tag].offset)
    DisposableEffect(state, tag) { onDispose { scroll[tag] = ScrollPosition(state.firstVisibleItemIndex, state.firstVisibleItemScrollOffset) } }
    if (LocalOnPage.current) ScrollToTopOnReselect(state)
    At(place.copy(inset = true, scrolls = true, hugs = false)) {
        LazyColumn(
            modifier,
            state,
            contentPadding = element.node.pad?.let {
                PaddingValues(it.start.dp, it.top.dp, it.end.dp, LocalContentPadding.current.calculateBottomPadding() + it.bottom.dp)
            } ?: PaddingValues(
                start = Space.sm,
                top = Space.xs,
                end = Space.sm,
                bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg,
            ),
            verticalArrangement = Arrangement.spacedBy(kind.gap.dp),
        ) {
            rows.forEachIndexed { i, row ->
                val header = row.node.kind as? UiNodeKind.SectionHeader
                if (header?.sticky == true) {
                    stickyHeader(row.keyAt(i), "sticky") { Node(row, Modifier.fillMaxWidth().background(AppTheme.colors.background)) }
                } else {
                    item(row.keyAt(i), row.node.kind::class) { Node(row, Modifier.animateItem().fillMaxWidth()) }
                }
            }
        }
    }
}

// A pull waits this long at most for the pages to come in, then lets go: they still arrive.
private const val PULL_WAIT_MS = 20_000L

/**
 * The state [PageScaffold] shows for the pages a `Page` follows, led by the first that Rust knows.
 * Saved data always shows: only a page with nothing saved is a skeleton or a problem. [pulled]: the
 * student asked for this refresh, so a failure of it is a toast.
 */
private fun pageStateOf(lead: ScriptPageStatus?, flow: String, pulled: Boolean): PageState<Unit> {
    lead ?: return PageState.Ready(Unit, 0L)
    // Seconds, as the rest of the app's pages give them.
    val savedAt = lead.updatedAtMs?.let { it / 1000 }
    val problem = lead.error?.let { Problem(ProblemKind.UNEXPECTED, "Couldn't refresh", it, flow, true, pulled, null) }
    val activity = when {
        lead.refreshing -> PageActivity.Refreshing(null)
        problem != null -> PageActivity.Stale(problem)
        else -> PageActivity.Idle
    }
    return when (lead.phase) {
        ScriptPagePhase.LOADING -> if (savedAt == null) PageState.Loading() else PageState.Ready(Unit, savedAt, PageActivity.Refreshing(null))
        ScriptPagePhase.FAILED -> if (savedAt == null) {
            PageState.Failed(problem?.copy(title = "Couldn't load this") ?: Problem(ProblemKind.UNEXPECTED, "Couldn't load this", "Please try again.", flow, true, true, null))
        } else {
            PageState.Ready(Unit, savedAt, activity)
        }
        // Paused and saved-only pages draw what is saved, with a line that says why it is not newer.
        ScriptPagePhase.READY, ScriptPagePhase.PAUSED, ScriptPagePhase.CACHE_ONLY -> PageState.Ready(Unit, savedAt ?: 0L, activity)
    }
}

private val ScriptPageStatus.busy: Boolean get() = refreshing || phase == ScriptPagePhase.LOADING

@Composable
private fun ScriptPage(element: UiElement, kind: UiNodeKind.Page, modifier: Modifier, tag: String) {
    val host = LocalScript.current
    val place = LocalPlace.current
    val names = remember(kind.page, kind.pages) { (listOfNotNull(kind.page) + kind.pages).distinct() }
    val statuses = LocalPageStatuses.current
    val lead = names.firstNotNullOfOrNull { statuses[it] }
    val latest by rememberUpdatedState(lead)
    var pulled by remember { mutableStateOf(false) }
    val state = remember(lead, pulled) { pageStateOf(lead, "ui.${host.screenId}", pulled) }
    val settled: suspend () -> Unit = {
        delay(Motion.LINGER.toLong())
        withTimeoutOrNull(PULL_WAIT_MS) { snapshotFlow { latest?.busy == true }.first { !it } }
    }
    if (pulled) {
        // A moment past the pull, so the failure it brought is drawn as the student's own first.
        LaunchedEffect(Unit) {
            settled()
            delay(Motion.SLOW.toLong())
            pulled = false
        }
    }
    val content = element.content
    val empty = content.singleOrNull()?.takeIf { it.node.kind is UiNodeKind.EmptyState }
    val body = @Composable {
        when {
            content.isEmpty() -> if (lead != null) ScriptSkeleton()
            content.any { it.fillsHeight } -> Column(Modifier.fillMaxSize()) {
                val only = content.singleOrNull()
                if (only == null) Stack(content) else key(only.keyAt(0)) { Node(only, Modifier.fillMaxSize()) }
            }
            else -> {
                val key = "$tag.scroll"
                val scroll = rememberScrollState(host.scroll[key].offset)
                DisposableEffect(scroll) { onDispose { host.scroll[key] = ScrollPosition(offset = scroll.value) } }
                if (LocalOnPage.current) ScrollToTopOnReselect(scroll)
                At(place.copy(scrolls = true)) {
                    Column(
                        Modifier.fillMaxSize().verticalScroll(scroll).padding(bottom = LocalContentPadding.current.calculateBottomPadding() + Space.lg),
                        Arrangement.spacedBy(Space.md),
                    ) { Stack(content) }
                }
            }
        }
    }
    val actions = element.slot(UiSlot.TRAILING)
    val toolbar = LocalScriptToolbar.current
    if (toolbar != null && actions.isNotEmpty()) {
        DisposableEffect(toolbar, host, actions) {
            toolbar.actions = {
                CompositionLocalProvider(LocalScript provides host) {
                    At(Place(inset = true, hugs = true)) { actions.forEach { Node(it) } }
                }
            }
            onDispose { toolbar.actions = null }
        }
    }
    Column(modifier) {
        if (toolbar == null && actions.isNotEmpty()) Row(Modifier.fillMaxWidth().padding(horizontal = Space.sm).testTag("$tag.actions"), Arrangement.End, Alignment.CenterVertically) {
            At(place.copy(inset = true, hugs = true)) { actions.forEachIndexed { i, action -> key(action.keyAt(i)) { Node(action) } } }
        }
        // Above the scaffold, so it stays while the page loads or fails.
        if (kind.semester) host.semesterPicker()
        PageScaffold(
            state,
            onRefresh = {
                // One refresh, the script's: Rust fetches the pages it follows and says when they are in.
                pulled = true
                host.send(UiEvent.Refresh)
                settled()
            },
            isEmpty = { empty != null },
            empty = { empty?.let { Node(it) } },
            modifier = Modifier.weight(1f),
            pullToRefresh = kind.pullToRefresh,
        ) {
            val updated = if (lead?.updatedAtMs == null) null else LocalUpdated.current
            CompositionLocalProvider(LocalUpdated provides updated) {
                Column(Modifier.fillMaxSize()) {
                    lead?.let { PageNotice(it, tag) }
                    Box(Modifier.weight(1f)) { body() }
                }
            }
        }
    }
}

/** Why a page shows only what is saved: a banner while it is paused, a quiet pill while only saved data is there. */
@Composable
private fun PageNotice(status: ScriptPageStatus, tag: String) {
    val text = status.notice ?: status.error
    when (status.phase) {
        ScriptPagePhase.PAUSED -> Callout(
            Lucide.Construction,
            AppTheme.tones.warning,
            text ?: "This is paused for a while. What is saved still shows.",
            Modifier.padding(horizontal = Space.sm, vertical = Space.xs).testTag("$tag.paused").semantics { liveRegion = LiveRegionMode.Polite },
            title = "Paused for now",
        )
        ScriptPagePhase.CACHE_ONLY -> Box(Modifier.fillMaxWidth().padding(vertical = Space.xs), Alignment.Center) {
            StatusChip(text ?: "Only saved data is available.", neutralTone, Modifier.testTag("$tag.saved"), Lucide.CloudOff)
        }
        ScriptPagePhase.LOADING, ScriptPagePhase.READY, ScriptPagePhase.FAILED -> {}
    }
}

@Composable
private fun ScriptPager(element: UiElement, kind: UiNodeKind.Pager, modifier: Modifier, host: ScriptHost) {
    val pages = element.content.ifEmpty { return }
    val keys = pages.mapIndexed { i, page -> page.keyAt(i) }
    val pager = rememberSyncedPager(keys, kind.selected) { page -> kind.onSelect?.let { host.send(UiEvent.Select(it, page)) } }
    LaunchedEffect(kind.selected, keys) {
        val to = keys.indexOf(kind.selected)
        // While it moves it is on its way there after a tap, or under a finger, whose page is sent when it settles.
        if (to >= 0 && to != pager.currentPage && !pager.isScrollInProgress) pager.animateScrollToPage(to)
    }
    val name = element.node.key
    DisposableEffect(host, name, pager, keys) {
        val link = LinkedPager(pager, keys)
        if (name.isNotEmpty()) host.pagers[name] = link
        onDispose { if (host.pagers[name] === link) host.pagers.remove(name) }
    }
    val onPage = LocalOnPage.current
    HorizontalPager(pager, modifier, key = { keys.getOrElse(it) { _ -> "#$it" } }, verticalAlignment = Alignment.Top) { i ->
        val page = pages.getOrNull(i) ?: return@HorizontalPager
        CompositionLocalProvider(LocalOnPage provides (onPage && pager.currentPage == i)) {
            Node(page, if (element.node.grow) Modifier.fillMaxSize() else Modifier.fillMaxWidth())
        }
    }
}

@Composable
private fun ScriptReveal(element: UiElement, kind: UiNodeKind.Reveal, modifier: Modifier) {
    val motion = MaterialTheme.motionScheme
    // A script stops sending the children as it closes; the last ones stay while it folds.
    val kept = remember { arrayOf(emptyList<UiElement>()) }
    if (element.content.isNotEmpty()) kept[0] = element.content
    AnimatedVisibility(
        kind.open,
        modifier,
        enter = expandVertically(motion.defaultSpatialSpec()) + fadeIn(motion.defaultEffectsSpec()),
        exit = shrinkVertically(motion.fastSpatialSpec()) + fadeOut(motion.fastEffectsSpec()),
    ) { Column { Stack(kept[0]) } }
}

// Data display ---------------------------------------------------------------------------------------

@Composable
private fun ScriptText(kind: UiNodeKind.Text, plain: Modifier) {
    val base = kind.style.of(kind.emphasized).let { if (kind.nums == false) it else it.nums() }
    val style = base.copy(
        fontWeight = kind.weight?.font ?: base.fontWeight,
        fontSize = kind.size?.sp ?: base.fontSize,
        letterSpacing = kind.tracking?.sp ?: base.letterSpacing,
        lineHeight = kind.leading?.em ?: base.lineHeight,
    )
    val ink = kind.tone?.takeIf { kind.deep }?.tone()?.onSubtle ?: kind.tone.textColor()
    val color = kind.alpha?.let { ink.copy(alpha = ink.alpha * it.toFloat().coerceIn(0f, 1f)) } ?: ink
    val modifier = if (kind.heading) plain.semantics { heading() } else plain
    if (kind.runs.isNotEmpty()) {
        val runs = kind.runs.map { run -> run to (run.tone?.let { if (run.deep) it.tone().onSubtle else it.textColor() } ?: Color.Unspecified) }
        val text = buildAnnotatedString {
            for ((run, tint) in runs) withStyle(
                SpanStyle(color = tint, fontWeight = run.weight?.font, fontSize = run.size?.sp ?: TextUnit.Unspecified, letterSpacing = run.tracking?.sp ?: TextUnit.Unspecified),
            ) { append(run.text) }
        }
        Text(text, modifier, color, style = style, textAlign = kind.align.text, maxLines = kind.maxLines?.toInt()?.coerceAtLeast(1) ?: Int.MAX_VALUE, overflow = TextOverflow.Ellipsis)
        return
    }
    if (kind.roll) {
        RollingText(kind.text, modifier, style, color)
        return
    }
    val lines = kind.maxLines?.toInt()?.coerceAtLeast(1) ?: Int.MAX_VALUE
    val align = kind.align.text
    val query = kind.highlight
    if (query.isNullOrEmpty()) {
        Text(kind.text, modifier, color, style = style, textAlign = align, maxLines = lines, overflow = TextOverflow.Ellipsis)
    } else {
        HighlightedText(kind.text, query, style.copy(textAlign = align), color, modifier, maxLines = lines)
    }
}

private val UiAlign.text: TextAlign
    get() = when (this) {
        UiAlign.START -> TextAlign.Start
        UiAlign.CENTER -> TextAlign.Center
        UiAlign.END -> TextAlign.End
    }

private val TextWeight.font: FontWeight
    get() = when (this) {
        TextWeight.REGULAR -> FontWeight.Normal
        TextWeight.MEDIUM -> FontWeight.Medium
        TextWeight.SEMI_BOLD -> FontWeight.SemiBold
        TextWeight.BOLD -> FontWeight.Bold
        TextWeight.EXTRA_BOLD -> FontWeight.ExtraBold
    }

/** A neutral fill's colour, as one thing on another; tinted fills are a frame's own. */
@Composable
private fun BoxFill.color(): Color = with(MaterialTheme.colorScheme) {
    when (this@color) {
        BoxFill.CARD -> AppTheme.colors.card
        BoxFill.SURFACE -> surface
        BoxFill.LOW -> surfaceContainerLow
        BoxFill.CONTAINER -> surfaceContainer
        BoxFill.HIGH -> surfaceContainerHigh
        BoxFill.HIGHEST -> surfaceContainerHighest
        BoxFill.VEIL -> LocalContentColor.current.copy(alpha = 0.12f)
        BoxFill.INK -> LocalContentColor.current
        BoxFill.ACCENT -> AppTheme.tones.accent
        BoxFill.TONAL -> secondaryContainer
        BoxFill.FADED -> onSurface.copy(alpha = 0.1f)
    }
}

/**
 * A bar to a value, its threshold labelled under it; on a tinted card its track is the ink's. A
 * live one is a wavy line in the ink, moving each second from `from_ms` to `to_ms`.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ScriptProgress(kind: UiNodeKind.ProgressBar, modifier: Modifier) {
    val ink = LocalContentColor.current
    val from = kind.fromMs
    val to = kind.toMs
    if (from != null && to != null && to > from) {
        // Read in the draw lambda only: the line moves each second without recomposing.
        val now = rememberNow(1_000)
        LinearWavyProgressIndicator(
            progress = { ((now.value - from).toFloat() / (to - from)).coerceIn(0f, 1f) },
            modifier = modifier.fillMaxWidth(),
            color = ink,
            trackColor = ink.copy(alpha = 0.24f),
        )
        return
    }
    val threshold = kind.threshold?.toFloat()
    Column(modifier) {
        ProgressBar(
            kind.value.toFloat().coerceIn(0f, 1f),
            kind.tone.tone().base,
            height = (kind.height ?: 6.0).dp,
            threshold = threshold,
            marker = kind.marker?.toFloat(),
            track = if (kind.veil) ink.copy(alpha = 0.14f) else MaterialTheme.colorScheme.surfaceContainerHighest,
            halo = LocalFill.current.takeOrElse { AppTheme.colors.card },
            animationSpec = if (kind.veil) MaterialTheme.motionScheme.slowSpatialSpec() else tween(Motion.SLOW * 2, easing = EaseOutCubic),
        )
        val label = kind.thresholdLabel
        if (label != null && threshold != null) {
            Text(
                label,
                Modifier.fillMaxWidth().padding(top = 2.dp).layout { m, c ->
                    val p = m.measure(c.copy(minWidth = 0))
                    layout(c.maxWidth, p.height) { p.place((c.maxWidth * threshold - p.width / 2f).roundToInt(), 0) }
                },
                style = MaterialTheme.typography.labelSmallSemiBold,
                color = ink.copy(alpha = 0.75f),
            )
        }
    }
}

@Composable
private fun ScriptGroupItem(element: UiElement, kind: UiNodeKind.GroupItem, modifier: Modifier, tag: String, host: ScriptHost) {
    val value = kind.value
    val secret = kind.secret && value != null
    var revealed by rememberSaveable(tag) { mutableStateOf(false) }
    val press = host.press(kind.onPress)
    // A secret is shown by a tap, so the row's own press waits for it to be shown; without one a tap hides it again.
    val tap = if (secret && (!revealed || press == null)) ({ revealed = !revealed }) else press
    val copies = kind.copy && value != null && !kind.disabled
    // The long press and the tap are one gesture here; GroupItem itself takes no tap then.
    val box = if (copies) modifier.copyable(value.orEmpty(), tap) else modifier
    Box(box) {
        GroupItem(
            kind.title,
            tag,
            kind.icon?.let(::scriptIcon),
            kind.supporting,
            !kind.disabled,
            tap.takeUnless { copies },
            groupItemEnd(element, kind, value?.let { if (secret && !revealed) masked(it) else it }, if (secret) revealed else null),
            kind.tone?.tone(),
            kind.on,
            element.slotOrNull(UiSlot.BELOW),
            kind.highlight,
            lead = element.slotOrNull(UiSlot.LEAD),
        )
    }
}

/** [value] as it shows; [revealed] is null when it is no secret, else whether it is shown. */
private fun groupItemEnd(element: UiElement, kind: UiNodeKind.GroupItem, value: String?, revealed: Boolean?): (@Composable () -> Unit)? {
    val slot = element.slotOrNull(UiSlot.TRAILING)
    if (slot == null && value == null && !kind.chevron) return null
    return {
        Row(horizontalArrangement = Arrangement.spacedBy(Space.xs), verticalAlignment = Alignment.CenterVertically) {
            value?.let { TrailingValue(it) }
            revealed?.let {
                Icon(if (it) Lucide.EyeOff else Lucide.Eye, if (it) "Shown" else "Hidden, tap to show", Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            slot?.invoke()
            if (kind.chevron) Chevron()
        }
    }
}

/** All but the last four, as a card number is shown. */
private fun masked(value: String) = if (value.length <= 4) "•".repeat(value.length) else "•".repeat(value.length - 4) + value.takeLast(4)

@Composable
private fun FactGrid(children: List<UiElement>, split: Boolean, modifier: Modifier, host: ScriptHost) {
    val big = AppTheme.shapes.cornerRadius(20.dp)
    val small = AppTheme.shapes.cornerRadius(6.dp)
    val pair = split && children.size >= 2
    val full = children.size - if (pair) 2 else 0
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        for (i in 0 until full) {
            val top = if (i == 0) big else small
            val bottom = if (i == children.lastIndex) big else small
            FactCell(children[i], Modifier.fillMaxWidth(), RoundedCornerShape(top, top, bottom, bottom), host)
        }
        if (pair) {
            val top = if (full == 0) big else small
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                FactCell(children[full], Modifier.weight(3f).fillMaxHeight(), RoundedCornerShape(top, small, small, big), host)
                FactCell(children.last(), Modifier.weight(2f).fillMaxHeight(), RoundedCornerShape(small, top, big, small), host)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FactCell(child: UiElement, modifier: Modifier, shape: RoundedCornerShape, host: ScriptHost) {
    val fact = child.node.kind as? UiNodeKind.InfoRow ?: return Node(child, modifier)
    val press = host.press(fact.onPress)
    val colors = MaterialTheme.colorScheme
    val tile = modifier.clip(shape).background(colors.surfaceContainerHigh).testTag("${host.screenId}.${child.node.key}")
    Column((if (press != null) tile.tappable(press, fact.label, Role.Button) else tile).padding(horizontal = 14.dp, vertical = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(scriptIcon(fact.icon), null, Modifier.size(14.dp), tint = colors.onSurfaceVariant)
            Spacer(Modifier.width(6.dp))
            Text(fact.label.orEmpty(), Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
            if (press != null) Icon(Lucide.ChevronRight, null, Modifier.size(18.dp), tint = colors.onSurfaceVariant.copy(alpha = 0.7f))
        }
        Spacer(Modifier.height(3.dp))
        Text(fact.text, style = MaterialTheme.typography.titleSmallEmphasized.nums())
    }
}

@Composable
private fun ScriptInfoRow(kind: UiNodeKind.InfoRow, modifier: Modifier, host: ScriptHost) {
    val press = host.press(kind.onPress)
    // InfoRow takes a tap only beside its copy button.
    val tapped = if (press != null && kind.copy == null) modifier.tappable(press, kind.label, Role.Button) else modifier
    InfoRow(scriptIcon(kind.icon), kind.tone.tone(), kind.copy, tapped, press) {
        kind.label?.let { Text(it, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        Text(kind.text, style = MaterialTheme.typography.bodyLarge)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ScriptHero(element: UiElement, kind: UiNodeKind.Hero, modifier: Modifier) {
    val tones = AppTheme.tones
    val tone = when (kind.mood) {
        HeroMood.CALM -> null
        HeroMood.LIVE -> tones.accentTone
        HeroMood.CELEBRATE -> tones.success
        HeroMood.CAUTION -> tones.warning
        HeroMood.URGENT -> tones.danger
    }
    val color = tone?.onSubtle ?: MaterialTheme.colorScheme.onSurface
    Column(
        modifier.fillMaxWidth().clip(AppTheme.shapes.extraLarge).background(tone?.subtle ?: AppTheme.colors.card)
            .then(if (tone == null) Modifier else Modifier.heroCookie())
            .padding(Space.lg + Space.xs),
        Arrangement.spacedBy(Space.xs),
    ) {
        CompositionLocalProvider(LocalContentColor provides color) {
            Text(kind.title, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmallEmphasized.nums(), color = color)
            kind.subtitle?.let { Text(it, style = MaterialTheme.typography.bodyMedium.nums(), color = color.copy(alpha = 0.8f)) }
            At(LocalPlace.current.copy(onCard = true, hugs = false)) { Stack(element.content) }
        }
    }
}

// Controls and forms ---------------------------------------------------------------------------------

@Composable
private fun ScriptButton(kind: UiNodeKind.Button, modifier: Modifier, host: ScriptHost) {
    val press = host.press(kind.onPress).takeUnless { kind.disabled }
    val size = if (kind.small) ButtonSize.Sm else ButtonSize.Md
    val icon = kind.icon?.let(::scriptIcon)
    val phase = when (kind.phase) {
        UiPhase.IDLE -> ActionPhase.Idle
        UiPhase.BUSY -> ActionPhase.Busy
        UiPhase.DONE -> ActionPhase.Done
    }
    if (phase != ActionPhase.Idle) {
        ActionButton(phase, press, kind.label, modifier, kind.busyLabel ?: "Working…", kind.doneLabel ?: "Done", size, icon)
        return
    }
    val variant = when (kind.style) {
        ButtonStyle.PRIMARY -> ButtonVariant.Primary
        ButtonStyle.TONAL -> ButtonVariant.Tonal
        ButtonStyle.OUTLINE -> ButtonVariant.Outline
        ButtonStyle.GHOST -> ButtonVariant.Ghost
        ButtonStyle.DANGER -> ButtonVariant.Danger
    }
    Button(press, modifier, variant, size, icon) { Text(kind.label, maxLines = 1, overflow = TextOverflow.Ellipsis) }
}

@Composable
private fun ScriptChoice(kind: UiNodeKind.ConnectedChoice, modifier: Modifier, tag: String, host: ScriptHost) {
    val scope = rememberCoroutineScope()
    val link = kind.pager?.let { host.pagers[it] }?.takeIf { linked -> linked.pages == kind.options.map { it.id } }
    // The pager knows first: the script hears of a swipe only once it has settled.
    val shown = link?.shown ?: kind.selected
    val selected = kind.options.firstOrNull { it.id == shown } ?: kind.options.firstOrNull() ?: return
    ConnectedChoice(
        kind.options,
        selected,
        onSelect = { option ->
            if (link != null) scope.launch { link.show(option.id) }
            host.send(UiEvent.Select(kind.onSelect, option.id))
        },
        tag = tag,
        key = { it.id },
        label = { it.label },
        modifier = modifier,
        icon = if (kind.options.all { it.icon != null }) ({ scriptIcon(it.icon.orEmpty()) }) else null,
        iconOnly = kind.iconOnly,
        labelOnSelected = kind.labelOnSelected,
        badge = { it.badge.toInt() },
        position = link?.let { { it.position } },
    )
}

@Composable
private fun ScriptSlider(kind: UiNodeKind.Slider, modifier: Modifier, host: ScriptHost) {
    // The script hears of it only when the finger lifts, and answers after: until then this is the value.
    var held by remember { mutableStateOf<Float?>(null) }
    var lifted by remember { mutableStateOf(false) }
    if (lifted) {
        LaunchedEffect(kind.value) {
            if (held?.toDouble()?.let { abs(it - kind.value) < 1e-3 } != true) delay(Motion.LINGER.toLong())
            held = null
            lifted = false
        }
    }
    val min = kind.min.toFloat()
    val max = kind.max.toFloat().coerceAtLeast(min + 1e-3f)
    AppSlider(
        (held ?: kind.value.toFloat()).coerceIn(min, max),
        { at ->
            lifted = false
            held = kind.step?.takeIf { it > 0 }?.let { (kind.min + round((at - kind.min) / it) * it).toFloat() } ?: at
        },
        modifier.described(kind.label),
        min..max,
        !kind.disabled,
        {
            held?.let { host.send(UiEvent.Number(kind.onChange, it.toDouble().coerceIn(kind.min, kind.max))) }
            lifted = true
        },
    )
}

@Composable
private fun ScriptTextField(kind: UiNodeKind.TextField, modifier: Modifier, host: ScriptHost) {
    val state = rememberSyncedTextFieldState(kind.value) { host.send(UiEvent.Text(kind.onChange, it)) }
    Column(modifier) {
        OutlinedTextField(
            state,
            Modifier.fillMaxWidth(),
            enabled = !kind.disabled,
            label = { Text(kind.label) },
            placeholder = kind.placeholder?.let { { Text(it) } },
            isError = kind.error != null,
            inputTransformation = kind.maxChars?.let { InputTransformation.maxLengthTrim(it.toInt()) },
            keyboardOptions = when (kind.input) {
                InputKind.TEXT -> KeyboardOptions(KeyboardCapitalization.Sentences)
                InputKind.NUMBER -> KeyboardOptions(keyboardType = KeyboardType.Decimal)
                InputKind.EMAIL -> KeyboardOptions(keyboardType = KeyboardType.Email)
                InputKind.PHONE -> KeyboardOptions(keyboardType = KeyboardType.Phone)
                InputKind.SEARCH -> KeyboardOptions(imeAction = ImeAction.Search)
            },
            lineLimits = if (kind.multiline) TextFieldLineLimits.MultiLine(minHeightInLines = 3) else TextFieldLineLimits.SingleLine,
        )
        FieldError(kind.error)
    }
}

@Composable
private fun ScriptDayPicker(kind: UiNodeKind.DayPicker, modifier: Modifier, tag: String, host: ScriptHost) {
    var open by remember { mutableStateOf(false) }
    Column(modifier) {
        FieldLabel(kind.label)
        PickerField(Lucide.Calendar, kind.day?.let { formatDay(it, "EEE, d MMM yyyy") } ?: "Pick a day", kind.error != null, { open = true }, Modifier.fillMaxWidth())
        FieldError(kind.error)
    }
    if (open) {
        val today = istDay(rememberNow().value)
        DayPicker(kind.day ?: today, kind.first..kind.last.coerceAtLeast(kind.first), { open = false }, setButton = Modifier.testTag("$tag.set")) {
            open = false
            host.send(UiEvent.Number(kind.onPick, it.toDouble()))
        }
    }
}

// Overlays and native slots --------------------------------------------------------------------------

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ScriptSheet(element: UiElement, kind: UiNodeKind.Sheet, tag: String, host: ScriptHost) {
    if (kind.tall) {
        val surface = MaterialTheme.colorScheme.surface
        AppSheet({ host.send(UiEvent.Action(kind.onDismiss)) }, tag, rememberAppSheetState(kind.halfStop), containerColor = surface, slimHandle = true) {
            // The sheet keeps clear of the gesture bar itself: no nav bar to clear in here.
            CompositionLocalProvider(LocalFill provides surface, LocalContentPadding provides PaddingValues()) {
                Column(Modifier.fillMaxWidth().fillMaxHeight(0.9f)) { At(Place(inset = true)) { Stack(element.content) } }
            }
        }
        return
    }
    AppSheet({ host.send(UiEvent.Action(kind.onDismiss)) }, tag, rememberAppSheetState(kind.halfStop)) {
        kind.title?.let {
            Text(it, Modifier.padding(start = Space.xl, end = Space.xl, bottom = Space.md).semantics { heading() }, style = MaterialTheme.typography.titleLarge)
        }
        if (element.content.any { it.fillsHeight }) {
            Column(Modifier.fillMaxWidth().padding(horizontal = Space.sm)) {
                At(Place(inset = false)) { Stack(element.content) }
            }
        } else {
            At(Place(inset = true, scrolls = true)) {
                Column(
                    Modifier.verticalScroll(rememberScrollState()).padding(
                        start = if (kind.halfStop) 24.dp else Space.lg,
                        end = if (kind.halfStop) 24.dp else Space.lg, bottom = Space.xl,
                    ),
                    Arrangement.spacedBy(Space.md),
                ) { Stack(element.content) }
            }
        }
    }
}

/**
 * A part the app draws for a script. Those that close are open while in the tree: closing one tells
 * the script ([UiNodeKind.NativeSlot.onDismiss]), which takes it out, so the same one opens again
 * when it is put back. Until then, or for a script that is not told, it stays shut here.
 */
@Composable
private fun NativeSlot(kind: UiNodeKind.NativeSlot, modifier: Modifier, host: ScriptHost) {
    var closed by remember(kind) { mutableStateOf(false) }
    val close = {
        closed = true
        host.press(kind.onDismiss)?.invoke()
        Unit
    }
    when (kind.slot) {
        NativeSlotKind.SEMESTER_PICKER -> Box(modifier) { host.semesterPicker() }
        NativeSlotKind.INSIGHTS_HINT -> InsightsHint(modifier)
        NativeSlotKind.INVITE_ONLY -> InviteOnlyView(modifier)
        NativeSlotKind.DOWNLOAD_FOLDER -> if (!closed) DownloadFolderDialog(close)
        NativeSlotKind.FACULTY_SHEET -> kind.arg?.takeUnless { closed }?.let { id ->
            val member by produceState<FacultyMember?>(null, id) {
                val saved = orNull { coreFlow("${host.screenId}.faculty") { core, flow -> core.cachedFaculty(flow) } }
                // Not in the saved list: the sheet gets the rest by the id.
                value = saved?.entries?.firstOrNull { it.empId == id } ?: FacultyMember(id, "Faculty", "", "", "", null, null)
            }
            member?.let { FacultyDetailSheet(it, "ui.${host.screenId}", close) }
        }
    }
}

// Drawn at the display's rate ------------------------------------------------------------------------

@Composable
private fun ScriptSpanBar(kind: UiNodeKind.SpanBar, modifier: Modifier) {
    val spans = kind.spans.map { TrackSpan(it.from.toFloat(), it.to.toFloat(), it.tone.tone(), it.fill.toFloat().coerceIn(0f, 1f)) }
    val from = kind.from.toFloat()
    val to = kind.to.toFloat()
    // End to end from the start, as a course's weights: only this bar shows how far each is filled.
    val joined = spans.indices.all { abs(spans[it].from - (if (it == 0) from else spans[it - 1].to)) < 1e-3f }
    when {
        kind.clock -> SpanBar(spans, from, to, modifier.described(kind.label), istMinute(rememberNow().value).toFloat())
        joined -> SegmentedBar(spans.map { it.copy(from = it.from - from, to = it.to - from) }, to - from, modifier.described(kind.label))
        else -> SpanBar(spans, from, to, modifier.described(kind.label))
    }
}

@Composable
private fun ScriptMonthGrid(kind: UiNodeKind.MonthGrid, modifier: Modifier, tag: String, host: ScriptHost) {
    val cells = kind.cells.associateBy { it.day }
    val days = List(daysInMonth(kind.first)) { i ->
        val cell = cells[kind.first + i]
        MonthDay(kind.first + i, cell?.tone?.tone(), label = cell?.label.orEmpty())
    }
    MonthGrid(days, istDay(rememberNow().value), kind.selected, kind.onSelect?.let { { day -> host.send(UiEvent.Number(it, day.toDouble())) } }, tag, modifier)
}

@Composable
private fun ScriptWeekStrip(kind: UiNodeKind.WeekStrip, modifier: Modifier, tag: String, host: ScriptHost) {
    if (kind.days.isEmpty()) return
    val scope = rememberCoroutineScope()
    val link = kind.pager?.let { host.pagers[it] }?.takeIf { linked -> linked.pages == kind.days.map { it.day.toString() } }
    WeekStrip(
        kind.days.map { WeekDay(it.day, it.count.toInt(), it.marked) },
        istDay(rememberNow().value),
        link?.shown?.toIntOrNull() ?: kind.selected,
        onSelect = { day ->
            if (link != null) scope.launch { link.show(day.toString()) }
            host.send(UiEvent.Number(kind.onSelect, day.toDouble()))
        },
        tag = tag,
        modifier = if (kind.onPrevious == null && kind.onNext == null) modifier.padding(horizontal = Space.sm) else {
            var offset by remember { mutableFloatStateOf(0f) }
            val threshold = with(androidx.compose.ui.platform.LocalDensity.current) { 40.dp.toPx() }
            modifier.padding(horizontal = Space.sm).draggable(rememberDraggableState { offset += it }, Orientation.Horizontal,
                onDragStarted = { offset = 0f },
                onDragStopped = {
                    if (abs(offset) >= threshold) host.press(if (offset > 0) kind.onPrevious else kind.onNext)?.invoke()
                })
        },
        position = link?.let { { it.position } },
    )
}

@Composable
private fun ScriptChart(kind: UiNodeKind.Chart, modifier: Modifier) {
    if (kind.points.isEmpty()) return
    val points = kind.points.map { ChartEntry(it.label, it.value, it.tone.tone()) }
    when (kind.chart) {
        ChartKind.LINE -> LineChart(points, Double::short, modifier, kind.min, kind.max, animate = !isReducedMotion(), description = kind.label)
        ChartKind.BARS -> BarChart(points, Double::short, modifier, kind.min, kind.max, animate = !isReducedMotion(), description = kind.label)
        ChartKind.STACK -> StackedBar(points, modifier, kind.label)
    }
}

/** At most two decimals, and none that say nothing: "8.25", "9". */
private fun Double.short(): String {
    val hundredths = (this * 100).roundToLong()
    return if (hundredths % 100 == 0L) "${hundredths / 100}" else "${hundredths / 100.0}"
}

@Composable
private fun ScriptDrawing(kind: UiNodeKind.Draw, modifier: Modifier, host: ScriptHost) {
    val motion = MaterialTheme.motionScheme
    val touches = remember { MutableInteractionSource() }
    val pressed by touches.collectIsPressedAsState()
    // Read while drawing, so a press or a new progress draws again without composing again.
    val press = animateFloatAsState(if (pressed) 1f else 0f, motion.fastSpatialSpec())
    val progress = animateFloatAsState(kind.progress.toFloat(), motion.slowSpatialSpec())
    val action = host.press(kind.onPress)
    DrawRecipeCanvas(
        kind.recipe,
        (if (action == null) modifier else modifier.tappable(action, kind.label, Role.Button, interaction = touches))
            .fillMaxWidth().aspectRatio(kind.aspect.toFloat().coerceAtLeast(0.1f)).described(kind.label),
        remember(press) { { press.value } },
        remember(progress) { { progress.value } },
        isReducedMotion(),
    )
}

// Tokens ---------------------------------------------------------------------------------------------

private fun Modifier.described(label: String?): Modifier = if (label == null) this else semantics { contentDescription = label }

/** Read out as one, by [label], when a script gives one. */
private fun Modifier.labelled(label: String?): Modifier = if (label == null) this else semantics(mergeDescendants = true) { contentDescription = label }

private val Gap.dp: Dp
    get() = when (this) {
        Gap.NONE -> 0.dp
        Gap.XS -> Space.xs
        Gap.SM -> Space.sm
        Gap.MD -> Space.md
        Gap.LG -> Space.lg
        Gap.XL -> Space.xl
        Gap.XXL -> Space.xxl
    }

@Composable
internal fun ScriptTone.tone(): Tone = when (this) {
    ScriptTone.NEUTRAL -> neutralTone
    ScriptTone.ACCENT -> AppTheme.tones.accentTone
    ScriptTone.SUCCESS -> AppTheme.tones.success
    ScriptTone.WARNING -> AppTheme.tones.warning
    ScriptTone.DANGER -> AppTheme.tones.danger
    ScriptTone.LAB -> AppTheme.tones.lab
    ScriptTone.QUIET -> quietTone
}

@Composable
private fun ScriptTone?.textColor(): Color = when (this) {
    null -> LocalContentColor.current
    ScriptTone.NEUTRAL, ScriptTone.QUIET -> MaterialTheme.colorScheme.onSurfaceVariant
    else -> tone().base
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ScriptTextStyle.of(emphasized: Boolean): TextStyle = with(MaterialTheme.typography) {
    when (this@of) {
        ScriptTextStyle.DISPLAY_LARGE -> if (emphasized) displayLargeEmphasized else displayLarge
        ScriptTextStyle.DISPLAY_MEDIUM -> if (emphasized) displayMediumEmphasized else displayMedium
        ScriptTextStyle.DISPLAY_SMALL -> if (emphasized) displaySmallEmphasized else displaySmall
        ScriptTextStyle.HEADLINE_LARGE -> if (emphasized) headlineLargeEmphasized else headlineLarge
        ScriptTextStyle.HEADLINE_MEDIUM -> if (emphasized) headlineMediumEmphasized else headlineMedium
        ScriptTextStyle.HEADLINE_SMALL -> if (emphasized) headlineSmallEmphasized else headlineSmall
        ScriptTextStyle.TITLE_LARGE -> if (emphasized) titleLargeEmphasized else titleLarge
        ScriptTextStyle.TITLE_MEDIUM -> if (emphasized) titleMediumEmphasized else titleMedium
        ScriptTextStyle.TITLE_SMALL -> if (emphasized) titleSmallEmphasized else titleSmall
        ScriptTextStyle.BODY_LARGE -> if (emphasized) bodyLargeEmphasized else bodyLarge
        ScriptTextStyle.BODY_MEDIUM -> if (emphasized) bodyMediumEmphasized else bodyMedium
        ScriptTextStyle.BODY_SMALL -> if (emphasized) bodySmallEmphasized else bodySmall
        ScriptTextStyle.LABEL_LARGE -> if (emphasized) labelLargeEmphasized else labelLarge
        ScriptTextStyle.LABEL_MEDIUM -> if (emphasized) labelMediumEmphasized else labelMedium
        ScriptTextStyle.LABEL_SMALL -> if (emphasized) labelSmallEmphasized else labelSmall
    }
}

/**
 * A Lucide icon by its name there, as scripts name them: also for what the shell lists of a script
 * pack, such as its screens on More. The library has no such list; one missing here is a plain dot.
 */
fun scriptIcon(name: String): ImageVector = when (name) {
    "arrow-down" -> Lucide.ArrowDown
    "arrow-down-right" -> Lucide.ArrowDownRight
    "arrow-left" -> Lucide.ArrowLeft
    "arrow-left-right" -> Lucide.ArrowLeftRight
    "arrow-right" -> Lucide.ArrowRight
    "arrow-up" -> Lucide.ArrowUp
    "arrow-up-down" -> Lucide.ArrowUpDown
    "arrow-up-right" -> Lucide.ArrowUpRight
    "at-sign" -> Lucide.AtSign
    "award" -> Lucide.Award
    "badge-check" -> Lucide.BadgeCheck
    "ban" -> Lucide.Ban
    "banknote" -> Lucide.Banknote
    "bed" -> Lucide.Bed
    "bed-double" -> Lucide.BedDouble
    "bell" -> Lucide.Bell
    "bell-off" -> Lucide.BellOff
    "bell-ring" -> Lucide.BellRing
    "book" -> Lucide.Book
    "book-open" -> Lucide.BookOpen
    "book-open-check" -> Lucide.BookOpenCheck
    "book-open-text" -> Lucide.BookOpenText
    "book-x" -> Lucide.BookX
    "bookmark" -> Lucide.Bookmark
    "bookmark-plus" -> Lucide.BookmarkPlus
    "bot" -> Lucide.Bot
    "briefcase" -> Lucide.Briefcase
    "bug" -> Lucide.Bug
    "building" -> Lucide.Building
    "building-2" -> Lucide.Building2
    "bus" -> Lucide.Bus
    "cake" -> Lucide.Cake
    "calculator" -> Lucide.Calculator
    "calendar" -> Lucide.Calendar
    "calendar-check" -> Lucide.CalendarCheck
    "calendar-clock" -> Lucide.CalendarClock
    "calendar-days" -> Lucide.CalendarDays
    "calendar-minus" -> Lucide.CalendarMinus
    "calendar-off" -> Lucide.CalendarOff
    "calendar-plus" -> Lucide.CalendarPlus
    "calendar-range" -> Lucide.CalendarRange
    "calendar-x" -> Lucide.CalendarX
    "camera" -> Lucide.Camera
    "car" -> Lucide.Car
    "chart-column" -> Lucide.ChartColumn
    "chart-line" -> Lucide.ChartLine
    "chart-pie" -> Lucide.ChartPie
    "check" -> Lucide.Check
    "check-check" -> Lucide.CheckCheck
    "chevron-down" -> Lucide.ChevronDown
    "chevron-left" -> Lucide.ChevronLeft
    "chevron-right" -> Lucide.ChevronRight
    "chevron-up" -> Lucide.ChevronUp
    "chevrons-down" -> Lucide.ChevronsDown
    "chevrons-up-down" -> Lucide.ChevronsUpDown
    "circle" -> Lucide.Circle
    "circle-alert" -> Lucide.CircleAlert
    "circle-check" -> Lucide.CircleCheck
    "circle-dot" -> Lucide.CircleDot
    "circle-minus" -> Lucide.CircleMinus
    "circle-pause" -> Lucide.CirclePause
    "circle-user" -> Lucide.CircleUser
    "circle-x" -> Lucide.CircleX
    "clipboard" -> Lucide.Clipboard
    "clipboard-list" -> Lucide.ClipboardList
    "clock" -> Lucide.Clock
    "cloud" -> Lucide.Cloud
    "cloud-download" -> Lucide.CloudDownload
    "cloud-off" -> Lucide.CloudOff
    "cloud-rain" -> Lucide.CloudRain
    "code-xml" -> Lucide.CodeXml
    "coffee" -> Lucide.Coffee
    "columns-3" -> Lucide.Columns3
    "construction" -> Lucide.Construction
    "contact" -> Lucide.Contact
    "cookie" -> Lucide.Cookie
    "copy" -> Lucide.Copy
    "crown" -> Lucide.Crown
    "database" -> Lucide.Database
    "door-open" -> Lucide.DoorOpen
    "dot" -> Lucide.Dot
    "download" -> Lucide.Download
    "dumbbell" -> Lucide.Dumbbell
    "ellipsis" -> Lucide.Ellipsis
    "ellipsis-vertical" -> Lucide.EllipsisVertical
    "external-link" -> Lucide.ExternalLink
    "eye" -> Lucide.Eye
    "eye-off" -> Lucide.EyeOff
    "file" -> Lucide.File
    "file-braces" -> Lucide.FileBraces
    "file-code" -> Lucide.FileCode
    "file-plus" -> Lucide.FilePlus
    "file-spreadsheet" -> Lucide.FileSpreadsheet
    "file-text" -> Lucide.FileText
    "file-x" -> Lucide.FileX
    "files" -> Lucide.Files
    "fingerprint-pattern" -> Lucide.FingerprintPattern
    "flag" -> Lucide.Flag
    "flame" -> Lucide.Flame
    "flask-conical" -> Lucide.FlaskConical
    "folder-archive" -> Lucide.FolderArchive
    "folder-down" -> Lucide.FolderDown
    "folder-open" -> Lucide.FolderOpen
    "footprints" -> Lucide.Footprints
    "forward" -> Lucide.Forward
    "funnel" -> Lucide.Funnel
    "gauge" -> Lucide.Gauge
    "gift" -> Lucide.Gift
    "github" -> Lucide.Github
    "globe" -> Lucide.Globe
    "graduation-cap" -> Lucide.GraduationCap
    "grip-vertical" -> Lucide.GripVertical
    "hash" -> Lucide.Hash
    "heart" -> Lucide.Heart
    "history" -> Lucide.History
    "hourglass" -> Lucide.Hourglass
    "house" -> Lucide.House
    "id-card" -> Lucide.IdCard
    "image" -> Lucide.Image
    "image-plus" -> Lucide.ImagePlus
    "inbox" -> Lucide.Inbox
    "indian-rupee" -> Lucide.IndianRupee
    "info" -> Lucide.Info
    "instagram" -> Lucide.Instagram
    "key-round" -> Lucide.KeyRound
    "key-square" -> Lucide.KeySquare
    "keyboard" -> Lucide.Keyboard
    "languages" -> Lucide.Languages
    "laptop" -> Lucide.Laptop
    "layers" -> Lucide.Layers
    "layout-grid" -> Lucide.LayoutGrid
    "leaf" -> Lucide.Leaf
    "library" -> Lucide.Library
    "lightbulb" -> Lucide.Lightbulb
    "link" -> Lucide.Link
    "list" -> Lucide.List
    "list-todo" -> Lucide.ListTodo
    "locate-fixed" -> Lucide.LocateFixed
    "lock" -> Lucide.Lock
    "lock-keyhole" -> Lucide.LockKeyhole
    "log-in" -> Lucide.LogIn
    "log-out" -> Lucide.LogOut
    "luggage" -> Lucide.Luggage
    "mail" -> Lucide.Mail
    "mail-check" -> Lucide.MailCheck
    "map-pin" -> Lucide.MapPin
    "medal" -> Lucide.Medal
    "megaphone" -> Lucide.Megaphone
    "message-circle" -> Lucide.MessageCircle
    "message-square" -> Lucide.MessageSquare
    "message-square-text" -> Lucide.MessageSquareText
    "microscope" -> Lucide.Microscope
    "minimize-2" -> Lucide.Minimize2
    "minus" -> Lucide.Minus
    "monitor" -> Lucide.Monitor
    "moon" -> Lucide.Moon
    "music" -> Lucide.Music
    "network" -> Lucide.Network
    "notebook-pen" -> Lucide.NotebookPen
    "package" -> Lucide.Package
    "palette" -> Lucide.Palette
    "panel-bottom" -> Lucide.PanelBottom
    "paperclip" -> Lucide.Paperclip
    "party-popper" -> Lucide.PartyPopper
    "pause" -> Lucide.Pause
    "pen-line" -> Lucide.PenLine
    "pencil" -> Lucide.Pencil
    "pencil-line" -> Lucide.PencilLine
    "percent" -> Lucide.Percent
    "phone" -> Lucide.Phone
    "pin" -> Lucide.Pin
    "pizza" -> Lucide.Pizza
    "plane" -> Lucide.Plane
    "play" -> Lucide.Play
    "plus" -> Lucide.Plus
    "pointer" -> Lucide.Pointer
    "presentation" -> Lucide.Presentation
    "printer" -> Lucide.Printer
    "puzzle" -> Lucide.Puzzle
    "qr-code" -> Lucide.QrCode
    "radio" -> Lucide.Radio
    "receipt" -> Lucide.Receipt
    "refresh-ccw" -> Lucide.RefreshCcw
    "refresh-cw" -> Lucide.RefreshCw
    "repeat" -> Lucide.Repeat
    "reply" -> Lucide.Reply
    "rocket" -> Lucide.Rocket
    "rotate-ccw" -> Lucide.RotateCcw
    "rotate-cw" -> Lucide.RotateCw
    "route" -> Lucide.Route
    "save" -> Lucide.Save
    "scale" -> Lucide.Scale
    "scan" -> Lucide.Scan
    "scan-face" -> Lucide.ScanFace
    "school" -> Lucide.School
    "search" -> Lucide.Search
    "send-horizontal" -> Lucide.SendHorizontal
    "server" -> Lucide.Server
    "server-crash" -> Lucide.ServerCrash
    "settings" -> Lucide.Settings
    "shapes" -> Lucide.Shapes
    "share" -> Lucide.Share
    "share-2" -> Lucide.Share2
    "sheet" -> Lucide.Sheet
    "shield" -> Lucide.Shield
    "shield-check" -> Lucide.ShieldCheck
    "shield-x" -> Lucide.ShieldX
    "sigma" -> Lucide.Sigma
    "signature" -> Lucide.Signature
    "sliders-horizontal" -> Lucide.SlidersHorizontal
    "smartphone" -> Lucide.Smartphone
    "smile" -> Lucide.Smile
    "snowflake" -> Lucide.Snowflake
    "soup" -> Lucide.Soup
    "sparkles" -> Lucide.Sparkles
    "split" -> Lucide.Split
    "square-activity" -> Lucide.SquareActivity
    "square-check-big" -> Lucide.SquareCheckBig
    "star" -> Lucide.Star
    "stethoscope" -> Lucide.Stethoscope
    "sun" -> Lucide.Sun
    "sun-medium" -> Lucide.SunMedium
    "sun-moon" -> Lucide.SunMoon
    "sunrise" -> Lucide.Sunrise
    "sunset" -> Lucide.Sunset
    "tag" -> Lucide.Tag
    "target" -> Lucide.Target
    "thermometer" -> Lucide.Thermometer
    "thumbs-down" -> Lucide.ThumbsDown
    "thumbs-up" -> Lucide.ThumbsUp
    "ticket" -> Lucide.Ticket
    "timer" -> Lucide.Timer
    "timer-off" -> Lucide.TimerOff
    "trash" -> Lucide.Trash
    "trash-2" -> Lucide.Trash2
    "trending-down" -> Lucide.TrendingDown
    "trending-up" -> Lucide.TrendingUp
    "triangle-alert" -> Lucide.TriangleAlert
    "trophy" -> Lucide.Trophy
    "umbrella" -> Lucide.Umbrella
    "undo-2" -> Lucide.Undo2
    "unlink" -> Lucide.Unlink
    "unplug" -> Lucide.Unplug
    "user" -> Lucide.User
    "user-check" -> Lucide.UserCheck
    "user-plus" -> Lucide.UserPlus
    "user-round" -> Lucide.UserRound
    "user-x" -> Lucide.UserX
    "users" -> Lucide.Users
    "utensils" -> Lucide.Utensils
    "utensils-crossed" -> Lucide.UtensilsCrossed
    "vibrate" -> Lucide.Vibrate
    "volleyball" -> Lucide.Volleyball
    "wallet" -> Lucide.Wallet
    "wallpaper" -> Lucide.Wallpaper
    "wand-sparkles" -> Lucide.WandSparkles
    "wifi" -> Lucide.Wifi
    "wrench" -> Lucide.Wrench
    "x" -> Lucide.X
    "zap" -> Lucide.Zap
    "zoom-in" -> Lucide.ZoomIn
    else -> Lucide.Dot
}
