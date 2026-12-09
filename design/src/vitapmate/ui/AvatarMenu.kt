package vitapmate.ui

import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import com.composables.icons.lucide.IdCard
import com.composables.icons.lucide.ImagePlus
import com.composables.icons.lucide.Lucide
import com.composables.icons.lucide.Trash2
import kotlinx.coroutines.launch
import vitapmate.data.Settings
import vitapmate.data.attempt
import vitapmate.observability.Log
import vitapmate.observability.flow

@Composable
fun AvatarMenu(expanded: Boolean, onDismiss: () -> Unit, vtopPhoto: String? = null) {
    val scope = rememberCoroutineScope()
    val pickPhoto = rememberAvatarPicker { saveAvatar ->
        scope.launch {
            attempt {
                flow("profile.photo.pick") { id ->
                    if (saveAvatar == null) return@flow Log.info("ui.profile", "photo pick cancelled", id)
                    saveAvatar()
                    Log.info("ui.profile", "photo set", id)
                }
            }.onFailure { showToast("Couldn't use that photo", "Try another image.", tone = ToastTone.Error) }
        }
    }
    val saveVtopPhoto = rememberSaveVtopAvatar()
    DropdownMenu(expanded, onDismiss, Modifier.testTag("avatar.menu")) {
        DropdownMenuItem(
            text = { Text("Choose photo") },
            onClick = {
                onDismiss()
                pickPhoto()
            },
            leadingIcon = { Icon(Lucide.ImagePlus, null) },
            modifier = Modifier.testTag("avatar.choose"),
        )
        if (!vtopPhoto.isNullOrEmpty()) {
            DropdownMenuItem(
                text = { Text("Use VTOP photo") },
                onClick = {
                    onDismiss()
                    scope.launch {
                        attempt {
                            flow("profile.photo.vtop") { id ->
                                saveVtopPhoto(vtopPhoto)
                                Log.info("ui.profile", "photo set from VTOP", id)
                            }
                        }.onFailure { showToast("Couldn't use the VTOP photo", "Choose one instead.", tone = ToastTone.Error) }
                    }
                },
                leadingIcon = { Icon(Lucide.IdCard, null) },
                modifier = Modifier.testTag("avatar.vtop"),
            )
        }
        if (Settings.current.avatarPath != null) {
            DropdownMenuItem(
                text = { Text("Remove photo") },
                onClick = {
                    onDismiss()
                    scope.launch { flow("profile.photo.remove") { id -> AvatarPhoto.remove().also { Log.info("ui.profile", "photo removed", id) } } }
                },
                leadingIcon = { Icon(Lucide.Trash2, null) },
                modifier = Modifier.testTag("avatar.remove"),
            )
        }
    }
}
