package vitapmate.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.*
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.emptyFlow

val LocalTabReselect = staticCompositionLocalOf<Flow<Unit>> { emptyFlow() }

@Composable
fun ScrollToTopOnReselect(state: LazyListState) {
    val reselect = LocalTabReselect.current
    LaunchedEffect(reselect, state) { reselect.collect { state.animateScrollToItem(0) } }
}

@Composable
fun ScrollToTopOnReselect(state: ScrollState) {
    val reselect = LocalTabReselect.current
    LaunchedEffect(reselect, state) { reselect.collect { state.animateScrollTo(0) } }
}
