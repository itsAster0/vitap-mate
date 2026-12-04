package vitapmate.features.outing

import vitapmate.ui.rememberHaptics
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.*
import androidx.compose.ui.unit.dp
import vitapmate.core.OutingAction
import vitapmate.core.OutingResult
import vitapmate.core.SettingChange
import vitapmate.core.WeekendOuting
import vitapmate.core.WeekendOutingForm
import vitapmate.core.checkWeekendOuting
import vitapmate.data.Settings
import vitapmate.ui.Space
import vitapmate.ui.formatDay
import vitapmate.ui.rememberNow

/**
 * The weekend outing form: a day VTOP offers (from tomorrow), a time slot, a place, the purpose
 * and a contact number (the last one used filled in). Checks from Rust ([checkWeekendOuting]),
 * shown after the first Review; Review asks to confirm, then sends once (flow `outing.apply`).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun WeekendSheet(form: WeekendOuting, onDismiss: () -> Unit, onMaybeSent: () -> Unit, onSent: (OutingResult) -> Unit) {
    val haptics = rememberHaptics()
    var day by rememberSaveable { mutableStateOf(form.dates.firstOrNull()) }
    var slot by rememberSaveable { mutableStateOf(form.slots.firstOrNull()?.value) }
    var place by rememberSaveable { mutableStateOf(form.places.firstOrNull()?.value) }
    var purpose by rememberSaveable { mutableStateOf("") }
    var contact by rememberSaveable { mutableStateOf(Settings.current.outingContact.orEmpty()) }
    var showErrors by rememberSaveable { mutableStateOf(false) }
    var phase by rememberSaveable(stateSaver = ApplyPhase.Saver) { mutableStateOf<ApplyPhase>(ApplyPhase.Editing()) }
    val now by rememberNow()
    val check = remember(form.rules, purpose, day, contact, now) { checkWeekendOuting(form.rules, purpose, day, contact, now) }
    fun shown(error: String?) = error.takeIf { showErrors }

    ApplySheet(
        "Weekend outing",
        form.hostel,
        phase,
        "outing.sheet.weekend",
        onReview = {
            if (listOf(check.purpose, check.day, check.contact).any { it != null } || slot == null || place == null) {
                showErrors = true
                phase = ApplyPhase.Editing("Check the fields marked in red.")
            } else {
                phase = ApplyPhase.Confirming
            }
        },
        onDismiss = onDismiss,
        onSent = onSent,
    ) {
        FieldLabel("Day", form.daysLabel)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalArrangement = Arrangement.spacedBy(Space.sm)) {
            form.dates.forEach { d ->
                ChoicePill(formatDay(d, "d MMM"), d == day, { day = d }, Modifier.testTag("outing.day.$d"), caption = formatDay(d, "EEE").uppercase())
            }
        }
        FieldError(shown(check.day))
        Spacer(Modifier.height(Space.md))
        FieldLabel("Time slot")
        // Two a row, as tall as the taller one, so a slot can wrap (after the dash, never inside a time).
        Column(verticalArrangement = Arrangement.spacedBy(Space.sm)) {
            form.slots.withIndex().chunked(2).forEach { row ->
                Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(Space.sm)) {
                    row.forEach { (i, s) ->
                        ChoicePill(s.label.replace(" AM", "\u00A0AM").replace(" PM", "\u00A0PM"), s.value == slot, { slot = s.value }, Modifier.weight(1f).fillMaxHeight().testTag("outing.slot.$i"), lines = 2)
                    }
                    if (row.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
        Spacer(Modifier.height(Space.md))
        FieldLabel("Place")
        FlowRow(horizontalArrangement = Arrangement.spacedBy(Space.sm), verticalArrangement = Arrangement.spacedBy(Space.sm)) {
            form.places.forEachIndexed { i, p ->
                ChoicePill(p.label, p.value == place, { place = p.value }, Modifier.testTag("outing.place.$i"))
            }
        }
        Spacer(Modifier.height(Space.md))
        TextInput(
            purpose, { purpose = it }, "Purpose", form.rules.purposeMaxLength.toInt(), shown(check.purpose), "outing.purpose",
            KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
        )
        Spacer(Modifier.height(Space.sm))
        TextInput(
            contact, { value -> if (value.all(Char::isDigit)) contact = value }, "Your contact number", 10, shown(check.contact), "outing.contact",
            KeyboardOptions(keyboardType = KeyboardType.Phone, imeAction = ImeAction.Done),
            counter = false,
        )
        form.parentContact?.let {
            Text("Parent contact on file: $it", Modifier.padding(start = 2.dp), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

    if (phase == ApplyPhase.Confirming) {
        val d = day
        val s = slot
        val p = place
        if (d == null || s == null || p == null) {
            phase = ApplyPhase.Editing()
            return
        }
        ConfirmDialog(
            "Apply for weekend outing?",
            listOf(
                "Day" to formatDay(d, "EEEE d MMM"),
                "Slot" to (form.slots.firstOrNull { it.value == s }?.label ?: s),
                "Place" to (form.places.firstOrNull { it.value == p }?.label ?: p),
                "Purpose" to tidy(purpose),
                "Contact" to contact.trim(),
            ),
            onApply = {
                phase = ApplyPhase.Sending
                val application = WeekendOutingForm(p, tidy(purpose), d, s, contact.trim())
                sendApplication(
                    "weekend",
                    { id, core -> core.outingAction(id, OutingAction.ApplyWeekend(application)) },
                    onResult = { result ->
                        if (result.done) {
                            haptics.confirm()
                            // The last contact number used, so it needs no typing every week.
                            Settings.set(SettingChange.OutingContact(application.contact))
                            phase = ApplyPhase.Sent(result)
                        } else phase = ApplyPhase.Editing(result.message)
                    },
                    onError = { message ->
                        phase = ApplyPhase.Editing(message)
                        onMaybeSent()
                    },
                    // Sent but no answer to show (the OTP prompt took over, or it stopped).
                    onDone = { if (phase == ApplyPhase.Sending) phase = ApplyPhase.Editing() },
                )
            },
            onEdit = { phase = ApplyPhase.Editing() },
        )
    }
}
