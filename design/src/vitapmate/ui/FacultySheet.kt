package vitapmate.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.BookOpen
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Inbox
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.MapPin
import com.composables.icons.lucide.Phone
import com.composables.icons.lucide.RotateCw
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import vitapmate.core.Contact
import vitapmate.core.ContactKind
import vitapmate.core.FacultyDetail
import vitapmate.core.FacultyMember
import vitapmate.data.AppCore
import vitapmate.data.InspectorOpener
import vitapmate.data.LocalInspector
import vitapmate.data.Problem
import vitapmate.data.attempt
import vitapmate.data.coreFlow
import vitapmate.data.offMain
import vitapmate.data.problemOf
import vitapmate.observability.Log
import vitapmate.observability.StateRegistry
import vitapmate.observability.flow

fun FacultyDetail.asMember() = FacultyMember(empId, name, initials, designation, school, cabin, email)

/**
 * One faculty member's details: the saved copy ([initial], else read here) at once, fetched when
 * nothing is saved or on Refresh. [onFetched] gets each fetched copy; [onLeave] closes every sheet
 * in the way when a problem's button opens another screen. Logs as [src].
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FacultyDetailSheet(
    member: FacultyMember,
    src: String,
    onDismiss: () -> Unit,
    initial: FacultyDetail? = null,
    onFetched: (FacultyDetail) -> Unit = {},
    onLeave: () -> Unit = onDismiss,
) {
    val scope = rememberCoroutineScope()
    var detail by remember(member.empId) { mutableStateOf(initial) }
    var problem by remember(member.empId) { mutableStateOf<Problem?>(null) }
    // True from the first frame when the saved copy still has to be read.
    var fetching by remember(member.empId) { mutableStateOf(initial == null) }

    suspend fun fetch(trigger: String) {
        if (fetching) return
        fetching = true
        problem = null
        var flowId = ""
        try {
            attempt {
                flow("faculty.detail") { id ->
                    flowId = id
                    Log.info(src, "fetch faculty detail", id, mapOf("trigger" to trigger))
                    withContext(Dispatchers.IO) { AppCore.await().fetchFacultyDetail(id, member.empId) }
                }
            }.onSuccess {
                detail = it
                onFetched(it)
            }.onFailure { problem = problemOf(it, flowId) }
        } finally {
            fetching = false
        }
    }

    LaunchedEffect(member.empId) {
        if (detail != null) return@LaunchedEffect
        detail = attempt { coreFlow("faculty.cached") { core, id -> core.cachedFacultyDetail(id, member.empId) } }.getOrNull()
        fetching = false
        if (detail == null) fetch("open")
    }
    LaunchedEffect(detail, fetching, problem) {
        StateRegistry.report(
            "ui.faculty.sheet",
            mapOf("loaded" to (detail != null), "fetching" to fetching, "cabin" to (detail?.cabin != null), "problem" to problem?.kind?.name),
        )
    }
    DisposableEffect(Unit) { onDispose { StateRegistry.remove("ui.faculty.sheet") } }

    val inspector = LocalInspector.current
    val signIn = LocalSignIn.current
    AppSheet(onDismiss, "faculty.sheet") {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = Space.lg, end = Space.lg, bottom = Space.xl),
            verticalArrangement = Arrangement.spacedBy(Space.sm),
        ) {
            val shown = detail
            FacultyHeader(member, shown)
            problem?.let { p ->
                // These open a screen, which would stay hidden behind the sheet.
                CompositionLocalProvider(LocalInspector provides InspectorOpener { onLeave(); inspector.open(it) }) {
                    ProblemBanner(
                        p,
                        { problem = null },
                        Modifier.testTag("faculty.sheet.problem"),
                        onRetry = { scope.launch { fetch("retry") } },
                        onSignIn = signIn?.let { open -> { onLeave(); open() } },
                    )
                }
            }
            if (shown != null) FacultyBody(shown) else if (fetching) FacultyBodySkeleton()
            // With nothing saved, the problem's own button retries until it is dismissed.
            if (shown != null || (!fetching && problem == null)) {
                Row(Modifier.fillMaxWidth(), Arrangement.Center, Alignment.CenterVertically) {
                    UpdatedLine(shown?.updatedAt ?: 0, refreshing = fetching)
                    if (!fetching) {
                        Button(
                            { scope.launch { fetch("button") } },
                            Modifier.testTag("faculty.sheet.refresh"),
                            ButtonVariant.Ghost,
                            ButtonSize.Sm,
                            Lucide.RotateCw,
                        ) { Text("Refresh") }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FacultyHeader(member: FacultyMember, detail: FacultyDetail?) {
    val scheme = MaterialTheme.colorScheme
    val tones = AppTheme.tones
    val tone = tones.accentTone
    val lines = listOf(
        detail?.designation?.ifBlank { null } ?: member.designation,
        listOf(detail?.department.orEmpty(), detail?.school?.ifBlank { null } ?: member.school).filter { it.isNotBlank() }.joinToString(" · "),
    ).filter { it.isNotBlank() }
    Segmented {
        Segment(color = tone.subtle) {
            Row(Modifier.padding(vertical = Space.xs), horizontalArrangement = Arrangement.spacedBy(Space.lg), verticalAlignment = Alignment.CenterVertically) {
                FacultyPhoto(detail?.photo.orEmpty(), member.initials)
                Column(Modifier.weight(1f)) {
                    Text(detail?.name?.ifBlank { null } ?: member.name, style = MaterialTheme.typography.titleLargeEmphasized, color = scheme.onSurface)
                    lines.forEach { Text(it, Modifier.padding(top = 2.dp), style = MaterialTheme.typography.bodySmall, color = tone.onSubtle) }
                }
            }
            (detail?.cabin ?: member.cabin)?.let { cabin ->
                val copy = rememberCopy()
                Row(
                    Modifier.padding(top = Space.md, bottom = Space.xs).clip(AppTheme.shapes.pill).background(tones.accent)
                        .copyable(cabin) { copy(cabin) }.heightIn(min = 40.dp).padding(horizontal = 14.dp).testTag("faculty.sheet.cabin"),
                    horizontalArrangement = Arrangement.spacedBy(Space.sm),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Lucide.MapPin, null, Modifier.size(15.dp), tint = tones.onAccent)
                    Text("Cabin $cabin", Modifier.weight(1f, fill = false), style = MaterialTheme.typography.labelLargeEmphasized, color = tones.onAccent)
                    Icon(Lucide.Copy, "Copy cabin", Modifier.size(14.dp), tint = tones.onAccent)
                }
            }
        }
    }
}

/** The VTOP [photo] (base64), or the [initials] when there is none or it can't be read. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FacultyPhoto(photo: String, initials: String) {
    val image by produceState<ImageBitmap?>(null, photo) {
        value = if (photo.isBlank()) null else offMain("ui.faculty", "photo") { decodeBase64Image(photo) }
    }
    val tones = AppTheme.tones
    val shape = MaterialShapes.Sunny.toShape()
    Box(Modifier.size(84.dp).clip(shape).background(tones.accent).testTag(if (image != null) "faculty.sheet.photo" else "faculty.sheet.initials"), Alignment.Center) {
        val shown = image
        if (shown != null) Image(shown, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else Text(initials, style = MaterialTheme.typography.titleLargeEmphasized, color = tones.onAccent)
    }
}

@Composable
private fun FacultyBody(detail: FacultyDetail) {
    val scheme = MaterialTheme.colorScheme
    val tone = AppTheme.tones.accentTone
    val email = detail.email
    val mobile = detail.mobile
    val intercom = detail.intercom
    val research = detail.research
    if (email != null || mobile != null || intercom != null) {
        Segmented(Modifier.testTag("faculty.sheet.contacts")) {
            email?.let { ContactRow(Contact("Email", it, ContactKind.EMAIL), Modifier.testTag("faculty.sheet.email")) }
            mobile?.let { ContactRow(Contact("Mobile", it, ContactKind.PHONE), Modifier.testTag("faculty.sheet.mobile")) }
            intercom?.let {
                val copy = rememberCopy()
                InfoRow(Lucide.Phone, tone, it, Modifier.testTag("faculty.sheet.intercom"), { copy(it) }) {
                    Text(it, style = MaterialTheme.typography.bodyLarge)
                    Text("Intercom", style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
                }
            }
        }
    } else if (detail.cabin == null) {
        Segmented(Modifier.testTag("faculty.sheet.no_contacts")) {
            InfoRow(Lucide.Inbox, neutralTone, null) {
                Text("VTOP has no cabin or contact details here", style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
            }
        }
    }
    if (detail.openHours.isNotEmpty()) {
        Column(Modifier.testTag("faculty.sheet.open_hours")) {
            SectionTitle("Open hours")
            Segmented {
                detail.openHours.forEach { hour ->
                    Segment {
                        Row(horizontalArrangement = Arrangement.spacedBy(Space.md)) {
                            Text(hour.day, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
                            Text(hour.timings, Modifier.weight(2f), style = MaterialTheme.typography.bodyMedium.nums(), textAlign = TextAlign.End)
                        }
                    }
                }
            }
        }
    }
    research?.let {
        Column(Modifier.testTag("faculty.sheet.research")) {
            SectionTitle("Research")
            Segmented { InfoRow(Lucide.BookOpen, tone, null) { Text(it, style = MaterialTheme.typography.bodyMedium) } }
        }
    }
    if (detail.more.isNotEmpty()) {
        Column(Modifier.testTag("faculty.sheet.more")) {
            SectionTitle("More details")
            Segmented { Segment { detail.more.forEach { FieldRow(it) } } }
        }
    }
}

@Composable
private fun FacultyBodySkeleton() = Segmented(Modifier.testTag("faculty.sheet.loading")) {
    repeat(3) {
        Segment {
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                Skeleton(width = 42.dp, height = 42.dp, radius = 21.dp)
                Column(verticalArrangement = Arrangement.spacedBy(Space.sm)) {
                    Skeleton(width = 180.dp)
                    Skeleton(width = 80.dp, height = 11.dp)
                }
            }
        }
    }
}
