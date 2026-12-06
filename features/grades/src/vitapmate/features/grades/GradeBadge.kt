package vitapmate.features.grades

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.unit.*
import vitapmate.ui.AppTheme

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun GradeBadge(grade: String, modifier: Modifier = Modifier, size: Dp = 44.dp) {
    val tone = gradeTone(grade)
    val letter = grade.trim().uppercase()
    val shape = if (letter == "S") MaterialShapes.Cookie9Sided.toShape() else AppTheme.shapes.tile
    Box(modifier.size(size).background(tone.subtle, shape), Alignment.Center) {
        Text(letter.ifEmpty { "–" }, style = MaterialTheme.typography.titleMediumEmphasized, color = tone.onSubtle)
    }
}
