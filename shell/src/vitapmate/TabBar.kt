package vitapmate

import androidx.compose.ui.graphics.Color
import androidx.compose.animation.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Bell
import com.composables.icons.lucide.CloudOff
import com.composables.icons.lucide.Lucide
import vitapmate.core.VitianStatus
import vitapmate.data.Activity
import vitapmate.data.AppStore
import vitapmate.data.OtpPrompt
import vitapmate.data.SemesterChoice
import vitapmate.data.demo
import vitapmate.data.epochDayOf
import vitapmate.data.isRunning
import vitapmate.data.problem
import vitapmate.features.developer.ActivitySheet
import vitapmate.features.settings.SemesterPickerSheet
import vitapmate.ui.AppTheme
import vitapmate.ui.Avatar
import vitapmate.ui.Feature
import vitapmate.ui.LocalUser
import vitapmate.ui.PdfMenu
import vitapmate.ui.formatDay
import vitapmate.ui.neutralTone
import vitapmate.ui.nums
import vitapmate.ui.rememberFeedbackUnread
import vitapmate.ui.rememberHaptics
import vitapmate.ui.rememberNow
import vitapmate.ui.seasonIcon
import vitapmate.ui.shortSemesterName

/** "Refreshing attendance" as "Attendance": the spinner next to it already says it is loading, and the bar is short. */
private fun thing(label: String) = label.removePrefix("Refreshing ").removePrefix("Loading ").replaceFirstChar { it.uppercase() }

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun TabBarLead() {
    var activity by rememberSaveable { mutableStateOf(false) }
    val now by rememberNow()
    val entries = Activity.entries
    val running = entries.lastOrNull { it.isRunning }
    val runningCount = entries.count { it.isRunning }
    val label = running?.let { thing(it.label) + (runningCount - 1).let { more -> if (more > 0) " +$more" else "" } }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            Modifier.clip(MaterialTheme.shapes.large).clickable(onClickLabel = "show activity") { activity = true }.padding(horizontal = 8.dp, vertical = 6.dp).testTag("bar.activity"),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AnimatedContent(
                label,
                transitionSpec = { (slideInVertically { it / 2 } + fadeIn()) togetherWith (slideOutVertically { -it / 2 } + fadeOut()) },
                label = "bar-lead",
            ) { text ->
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (text != null) LoadingIndicator(Modifier.size(20.dp))
                    val today = epochDayOf(now)
                    Text(
                        text ?: remember(today) { formatDay(today, "EEE, d MMM") },
                        style = MaterialTheme.typography.titleMedium,
                        color = if (text != null) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        AnimatedVisibility(Activity.offline && running == null, enter = scaleIn() + fadeIn(), exit = scaleOut() + fadeOut()) {
            IconButton({ activity = true }, Modifier.testTag("bar.offline")) {
                Icon(Lucide.CloudOff, "Offline", Modifier.size(20.dp), tint = neutralTone.base)
            }
        }
    }
    if (activity) {
        ActivitySheet(
            onDismiss = { activity = false },
            onRefreshAll = FetchAll::start,
            refreshRunning = FetchAll.running,
            refreshStatus = FetchAll.status,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ActivityTitle(title: String) {
    var activity by rememberSaveable { mutableStateOf(false) }
    val running = Activity.entries.lastOrNull { it.isRunning }?.label?.let(::thing)
    Box(Modifier.clip(MaterialTheme.shapes.large).clickable(onClickLabel = "show activity") { activity = true }.testTag("bar.activity")) {
        AnimatedContent(
            running,
            transitionSpec = { (slideInVertically { it / 2 } + fadeIn()) togetherWith (slideOutVertically { -it / 2 } + fadeOut()) },
            label = "bar-title",
        ) { label ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                if (label != null) LoadingIndicator(Modifier.size(24.dp))
                Text(
                    label ?: title,
                    color = if (label != null) MaterialTheme.colorScheme.onSurfaceVariant else Color.Unspecified,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
    if (activity) {
        ActivitySheet(
            onDismiss = { activity = false },
            onRefreshAll = FetchAll::start,
            refreshRunning = FetchAll.running,
            refreshStatus = FetchAll.status,
        )
    }
}

@Composable
fun ChangesButton(onClick: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val unseen = rememberUnseenChanges()
    val label = if (unseen > 0) "Changes, $unseen new" else "Changes"
    Box(
        Modifier.size(48.dp).clip(CircleShape)
            .clickable(onClickLabel = label, onClick = onClick)
            .semantics { contentDescription = label }
            .testTag("header.changes"),
        Alignment.Center,
    ) {
        Box {
            Icon(
                Lucide.Bell,
                null,
                Modifier.size(21.dp),
                tint = if (unseen > 0) scheme.onSurface else scheme.onSurfaceVariant,
            )
            if (unseen > 0) {
                Box(
                    Modifier
                        .align(Alignment.TopEnd)
                        .offset(x = 6.dp, y = (-5).dp)
                        .defaultMinSize(minWidth = 17.dp, minHeight = 17.dp)
                        .background(scheme.error, CircleShape)
                        .padding(horizontal = 4.dp),
                    Alignment.Center,
                ) {
                    Text(
                        if (unseen > 9) "9+" else "$unseen",
                        style = MaterialTheme.typography.labelSmall.nums(),
                        color = scheme.onError,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

@Composable
fun AccountButton(feature: Feature?, onClick: () -> Unit) {
    val tones = AppTheme.tones
    val scheme = MaterialTheme.colorScheme
    val haptics = rememberHaptics()
    var menu by remember { mutableStateOf(false) }
    val pdf = feature?.pdf
    val otp by OtpPrompt.challenge.collectAsState()
    val feedbackUnread = rememberFeedbackUnread()
    val vitian = AppStore.view.vitian
    val vitianExpired = AppStore.view.features.vitianBackup && vitian.available && !AppStore.view.account.demo && vitian.enabled && vitian.status is VitianStatus.Expired
    val dot = when {
        otp != null || feedbackUnread > 0 -> tones.accentTone.base
        vitianExpired || Activity.latestFinished?.problem != null -> tones.warning.base
        else -> null
    }
    Box {
        Box(
            Modifier.size(48.dp).clip(CircleShape)
                .combinedClickable(
                    onClickLabel = "Settings",
                    onLongClickLabel = if (pdf != null) "Share or print as PDF" else null,
                    onLongClick = pdf?.let { { haptics.tick(); menu = true } },
                    onClick = onClick,
                )
                .testTag("header.account"),
            Alignment.Center,
        ) {
            Box {
                Avatar(LocalUser.current?.firstOrNull()?.uppercase().orEmpty(), 32.dp)
                if (dot != null) {
                    Box(Modifier.align(Alignment.TopEnd).size(10.dp).border(2.dp, scheme.background, CircleShape).padding(2.dp).background(dot, CircleShape))
                }
            }
        }
        if (pdf != null) PdfMenu(feature.id, menu, { menu = false }, pdf)
    }
}

@Composable
fun SemesterButton() {
    var open by rememberSaveable { mutableStateOf(false) }
    val list = SemesterChoice.semesters
    val other = list?.takeIf { it.selected != null && it.items.firstOrNull()?.id != it.selected }?.items?.firstOrNull { it.id == list.selected }
    AnimatedVisibility(other != null, enter = scaleIn() + fadeIn(), exit = scaleOut() + fadeOut()) {
        val shown = other ?: return@AnimatedVisibility
        val warning = AppTheme.tones.warning
        Row(
            Modifier.minimumInteractiveComponentSize().testTag("bar.semester")
                .semantics(mergeDescendants = true) { contentDescription = "Showing ${shortSemesterName(shown)}; a newer semester is out" }
                .clip(CircleShape).background(warning.subtle).clickable(onClickLabel = "choose semester") { open = true }
                .padding(start = 8.dp, end = 12.dp, top = 6.dp, bottom = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(seasonIcon(shown.season), null, Modifier.size(18.dp), tint = warning.onSubtle)
            Text(shortSemesterName(shown), style = MaterialTheme.typography.labelLarge, color = warning.onSubtle, maxLines = 1)
        }
    }
    if (open) SemesterPickerSheet { open = false }
}
