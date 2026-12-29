package hex.vncvltvred.menrva.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import hex.vncvltvred.menrva.tr

@Composable
internal fun TextStyleScopeBar(
    scope: TextStyleScope,
    modifier: Modifier = Modifier,
    ink: Color,
    fill: Color,
    selectAll: () -> Unit,
) {
    val label = when (scope) {
        TextStyleScope.WHOLE -> tr("Whole text")
        TextStyleScope.SELECTION -> tr("Selected characters")
        TextStyleScope.TYPING -> tr("Next typed characters")
    }
    Row(
        modifier.fillMaxWidth().height(34.dp).padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(label, color = ink, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        Text(
            tr("Select All"), color = ink.copy(alpha = if (scope == TextStyleScope.WHOLE) 0.55f else 1f),
            fontSize = 12.sp, maxLines = 1,
            modifier = Modifier.clip(RoundedCornerShape(8.dp)).background(fill)
                .clickable(enabled = scope != TextStyleScope.WHOLE, onClick = selectAll)
                .padding(horizontal = 9.dp, vertical = 6.dp),
        )
    }
}
