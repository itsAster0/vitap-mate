package vitapmate.features.login

import androidx.compose.foundation.*
import androidx.compose.foundation.interaction.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.*
import androidx.compose.foundation.text.input.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.X
import vitapmate.core.otpCodeMaxLen
import vitapmate.ui.IconAction
import vitapmate.ui.Space
import vitapmate.ui.rememberSyncedTextFieldState
import vitapmate.ui.system.IconActionKind

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun OtpField(
    code: String,
    onChange: (String) -> Unit,
    isError: Boolean,
    onDone: () -> Unit,
    focus: FocusRequester,
    modifier: Modifier = Modifier,
    readOnly: Boolean = false,
) {
    val scheme = MaterialTheme.colorScheme
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    val state = rememberSyncedTextFieldState(code, onChange)
    val shape = MaterialTheme.shapes.large
    val border = when {
        isError -> scheme.error
        focused -> scheme.primary
        else -> Color.Transparent
    }
    val compact = state.text.length > 12
    val textStyle = (if (compact) MaterialTheme.typography.titleMedium else MaterialTheme.typography.headlineSmallEmphasized).copy(
        color = scheme.onSurface,
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = if (compact) 1.sp else 2.5.sp,
        textAlign = TextAlign.Center,
    )
    val maxLen = remember { otpCodeMaxLen().toInt() }
    val filter = remember(maxLen) {
        InputTransformation {
            val clean = asCharSequence().filter { it.code in 0x21..0x7E }.take(maxLen)
            if (clean.length != length || clean.toString() != asCharSequence().toString()) {
                replace(0, length, clean)
            }
        }
    }
    BasicTextField(
        state,
        modifier.fillMaxWidth().focusRequester(focus).testTag("otp.code").semantics { contentType = ContentType.SmsOtpCode },
        readOnly = readOnly,
        inputTransformation = filter,
        textStyle = textStyle,
        keyboardOptions = KeyboardOptions(
            keyboardType = KeyboardType.Ascii,
            autoCorrectEnabled = false,
            imeAction = ImeAction.Done,
        ),
        onKeyboardAction = { onDone() },
        lineLimits = TextFieldLineLimits.SingleLine,
        interactionSource = interaction,
        cursorBrush = SolidColor(scheme.primary),
        decorator = TextFieldDecorator { input ->
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 60.dp)
                    .background(scheme.surfaceContainerHigh, shape)
                    .border(2.dp, border, shape)
                    .padding(horizontal = Space.md),
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.fillMaxWidth().padding(horizontal = 32.dp), contentAlignment = Alignment.Center) {
                    if (state.text.isEmpty()) {
                        Text(
                            "Code from email",
                            style = MaterialTheme.typography.titleMedium.copy(
                                color = scheme.onSurfaceVariant.copy(alpha = 0.6f),
                                textAlign = TextAlign.Center,
                            ),
                        )
                    }
                    input()
                }
                if (state.text.isNotEmpty() && !readOnly) {
                    IconAction(
                        { state.clearText() },
                        "Clear code",
                        Modifier.align(Alignment.CenterEnd).size(36.dp).testTag("otp.clear"),
                        kind = IconActionKind.Plain,
                    ) {
                        Icon(Lucide.X, "Clear code", Modifier.size(18.dp), tint = scheme.onSurfaceVariant)
                    }
                }
            }
        },
    )
}
