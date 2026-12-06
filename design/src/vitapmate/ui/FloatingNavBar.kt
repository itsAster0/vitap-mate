package vitapmate.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp

val FloatingNavBarHeight = 62.dp
val FloatingNavBarPad = 5.dp

/** Floating navigation bar rendered by the active [vitapmate.ui.system.NavBarRenderer]. */
@Composable
fun FloatingNavBar(
    tabs: List<Feature>,
    position: () -> Float,
    modifier: Modifier = Modifier,
    trackModifier: Modifier = Modifier,
    lift: () -> Float = { 0f },
    dragVelocity: () -> Float = { 0f },
    filledIcon: (Feature) -> ImageVector = { it.icon },
    itemModifier: @Composable (index: Int, feature: Feature) -> Modifier,
) = AppTheme.design.navBar.Draw(
    tabs = tabs,
    position = position,
    modifier = modifier,
    trackModifier = trackModifier,
    lift = lift,
    dragVelocity = dragVelocity,
    filledIcon = filledIcon,
    itemModifier = itemModifier,
)
