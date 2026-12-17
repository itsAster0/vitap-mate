package vitapmate

import androidx.compose.foundation.*
import vitapmate.data.AppStore
import vitapmate.data.demo
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.*
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Sparkles
import vitapmate.core.CustomRow
import vitapmate.data.SemesterChoice
import vitapmate.data.Settings
import vitapmate.features.account.VitianBackupSheet
import vitapmate.features.settings.BackgroundSyncSetting
import vitapmate.features.settings.InsightsSetting
import vitapmate.features.settings.LiveUpdatesSetting
import vitapmate.features.settings.OtpAutofillSetting
import vitapmate.features.settings.SyncOptions
import vitapmate.features.settings.VitianBackupSetting
import vitapmate.ui.ListGroup
import vitapmate.ui.Space
import vitapmate.ui.shortSemesterName

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Onboarding(onDone: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val host = LocalHostAppActions.current
    val semester = SemesterChoice.semesters?.let { list -> list.items.firstOrNull { it.id == list.selected } }
    var vitianSheet by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().background(scheme.background).systemBarsPadding().testTag("onboarding.screen"), Alignment.TopCenter) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxSize()) {
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                Box(Modifier.padding(start = Space.xl, top = Space.xxl).size(140.dp, 104.dp)) {
                    Box(Modifier.offset(56.dp, 46.dp).size(52.dp).background(scheme.tertiaryContainer, MaterialShapes.Circle.toShape()))
                    Box(Modifier.offset(88.dp, 0.dp).size(38.dp).rotate(18f).background(scheme.secondaryContainer, MaterialShapes.Square.toShape()))
                    Box(Modifier.size(88.dp).background(scheme.primaryContainer, MaterialShapes.Cookie9Sided.toShape()), Alignment.Center) {
                        Icon(Lucide.Sparkles, null, Modifier.size(36.dp), tint = scheme.onPrimaryContainer)
                    }
                }
                Spacer(Modifier.height(Space.lg))
                Text("Make it yours", Modifier.padding(horizontal = Space.xl), style = MaterialTheme.typography.displaySmallEmphasized)
                Spacer(Modifier.height(Space.sm))
                Text(
                    "${semester?.let(::shortSemesterName) ?: "Your semester"} is ready. Turn on what you'd like — you can change any of these later in Settings.",
                    Modifier.padding(horizontal = Space.xl),
                    style = MaterialTheme.typography.bodyLarge,
                    color = scheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(Space.md))
                InsightsSetting()
                host.HostSettingRow(CustomRow.CLASS_MODE)
                LiveUpdatesSetting()
                // Check for changes runs in the background, so OTP auto-fill comes first.
                if (!AppStore.view.account.demo) {
                    ListGroup("OTP auto-fill", footer = "Fills in VTOP's login OTP for you, so the app can check for changes in the background on your phone.") { OtpAutofillSetting() }
                }
                if (AppStore.view.features.vitianBackup && AppStore.view.vitian.available && !AppStore.view.account.demo) {
                    ListGroup("Backup session", footer = "Stays signed in longer on your phone so attendance, timetable, marks, and exams keep refreshing without VTOP OTP prompts.") {
                        VitianBackupSetting { vitianSheet = true }
                    }
                }
                BackgroundSyncSetting {}
                if (Settings.current.backgroundSync) SyncOptions()
                host.HostSettingRow(CustomRow.CALENDAR)
                Spacer(Modifier.height(Space.lg))
            }
            Button(
                onDone,
                modifier = Modifier.fillMaxWidth().padding(horizontal = Space.xl, vertical = Space.lg)
                    .heightIn(min = ButtonDefaults.MediumContainerHeight).testTag("onboarding.done"),
                shapes = ButtonDefaults.shapes(),
            ) {
                Text("Done", style = MaterialTheme.typography.titleSmall)
            }
        }
    }
    if (vitianSheet) VitianBackupSheet { vitianSheet = false }
}
