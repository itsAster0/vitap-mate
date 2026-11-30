package vitapmate.ui

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.*
import androidx.compose.ui.unit.*

/** A card-shaped skeleton, repeated [count] times, for list screens. */
@Composable
fun SkeletonList(modifier: Modifier = Modifier, count: Int = 5, height: Dp = 96.dp) {
    Column(modifier) {
        repeat(count) {
            SectionCard(Modifier.fillMaxWidth().padding(bottom = Space.md)) {
                Row(Modifier.heightIn(min = height - Space.lg * 2), verticalAlignment = Alignment.CenterVertically) {
                    Skeleton(width = 44.dp, height = 44.dp, radius = Radii.md)
                    Spacer(Modifier.width(Space.md))
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.Center) {
                        Skeleton(width = 180.dp, height = 14.dp)
                        Spacer(Modifier.height(Space.sm))
                        Skeleton(width = 110.dp, height = 11.dp)
                    }
                }
            }
        }
    }
}
