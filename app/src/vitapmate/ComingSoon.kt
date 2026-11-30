package vitapmate

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import com.composables.icons.lucide.Construction
import com.composables.icons.lucide.Lucide
import vitapmate.ui.EmptyView

/** A feature that isn't built yet. */
@Composable
fun ComingSoon(id: String) {
    val feature = featureById(id)
    Box(Modifier.fillMaxSize(), Alignment.Center) {
        EmptyView(feature?.icon ?: Lucide.Construction, "Coming soon", message = "${feature?.label ?: id} isn't available yet.")
    }
}
