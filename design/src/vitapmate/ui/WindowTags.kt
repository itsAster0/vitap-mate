package vitapmate.ui

import androidx.compose.ui.Modifier

/** Shows test tags as resource ids to adb and uiautomator; a dialog or sheet is its own window and needs its own. Nothing on iOS. */
expect fun Modifier.tagsAsResourceIds(): Modifier
