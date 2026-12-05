package vitapmate.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.*
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow
import vitapmate.data.LocalPageVisible

val LocalTabReselect = staticCompositionLocalOf<Flow<Unit>> { emptyFlow() }

@Composable
fun ScrollToTopOnReselect(state: LazyListState) {
    val reselect = LocalTabReselect.current
    val visible by rememberUpdatedState(LocalPageVisible.current)
    LaunchedEffect(reselect, state) { reselect.collect { if (visible) state.animateScrollToItem(0) } }
}

@Composable
fun ScrollToTopOnReselect(state: ScrollState) {
    val reselect = LocalTabReselect.current
    val visible by rememberUpdatedState(LocalPageVisible.current)
    LaunchedEffect(reselect, state) { reselect.collect { if (visible) state.animateScrollTo(0) } }
}
