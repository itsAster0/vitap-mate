package vitapmate.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.composables.icons.lucide.Copy
import com.composables.icons.lucide.Eye
import com.composables.icons.lucide.EyeOff
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Mail
import com.composables.icons.lucide.MessageCircle
import com.composables.icons.lucide.Phone
import vitapmate.core.Contact
import vitapmate.core.ContactKind
import vitapmate.core.Field

@Composable
fun ContactRow(contact: Contact, modifier: Modifier = Modifier, tone: Tone = AppTheme.tones.accentTone) {
    val uri = LocalUriHandler.current
    val digits = contact.value.filter(Char::isDigit)
    val (icon, link) = when (contact.kind) {
        ContactKind.EMAIL -> Lucide.Mail to "mailto:${contact.value}"
        // wa.me takes the number with its country code.
        ContactKind.WHATS_APP -> Lucide.MessageCircle to "https://wa.me/${if (digits.length == 10) "91$digits" else digits}"
        ContactKind.PHONE -> Lucide.Phone to "tel:$digits"
    }
    InfoRow(icon, tone, contact.value, modifier, { runCatching { uri.openUri(link) } }) {
        Text(contact.value, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(contact.label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
fun InfoRow(icon: ImageVector, tone: Tone, copy: String?, modifier: Modifier = Modifier, onTap: (() -> Unit)? = null, text: @Composable ColumnScope.() -> Unit) {
    val copier = rememberCopy()
    Row(
        modifier.fillMaxWidth().heightIn(min = 64.dp).clip(SegmentShape).background(AppTheme.colors.card)
            .then(if (copy != null) Modifier.copyable(copy, onTap) else Modifier)
            .padding(start = Space.lg, end = if (copy != null) Space.xs else Space.lg, top = Space.md, bottom = Space.md),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconCircle(icon, tone)
        Column(Modifier.weight(1f), content = text)
        if (copy != null) {
            IconAction({ copier(copy) }, "Copy") { Icon(Lucide.Copy, "Copy", Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
}

@Composable
fun FieldRow(field: Field, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    var revealed by rememberSaveable(field.label) { mutableStateOf(!field.secret) }
    val value = if (revealed) field.value else masked(field.raw)
    val label = @Composable { Text(field.label, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant) }
    val shown = @Composable {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(value, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurface)
            if (field.secret) {
                Spacer(Modifier.width(6.dp))
                Icon(if (revealed) Lucide.EyeOff else Lucide.Eye, if (revealed) "Hide" else "Show", Modifier.size(14.dp), tint = scheme.onSurfaceVariant)
            }
        }
    }
    val tap = if (field.secret) ({ revealed = !revealed }) else null
    if (value.length > 22) {
        Column(modifier.fillMaxWidth().copyable(field.raw, tap).padding(vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            label()
            shown()
        }
    } else {
        Row(modifier.fillMaxWidth().copyable(field.raw, tap).padding(vertical = 6.dp), verticalAlignment = Alignment.Top) {
            Column(Modifier.weight(1f)) { label() }
            Spacer(Modifier.width(Space.md))
            shown()
        }
    }
}

private fun masked(value: String) = if (value.length <= 4) value else "•".repeat(value.length - 4) + value.takeLast(4)
