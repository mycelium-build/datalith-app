package build.mycelium.datalith.native.parity

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.IconId
import build.mycelium.datalith.core.SettingsPage
import build.mycelium.datalith.core.catalog
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.pixel

// The generic renderer of a settings page (architecture §12.4): its title, then each group of
// rows the core lists, each drawn by its SettingControl. No page has rows of its own here.

/** The name of Back, the catalog's, for the page's back button. */
internal val backLabel: String by lazy {
    catalog(java.util.Locale.getDefault().toLanguageTag())
        .commands
        .first { it.id == CommandId.NAV_BACK }
        .label
}

/** A settings page of the core: Back and its title, then its groups. Back pops it in the core. */
@Composable
fun SettingsPageView(page: SettingsPage, dispatch: (Action) -> Unit, modifier: Modifier) {
    Column(modifier.navigationBarsPadding()) {
        Row(
            Modifier.fillMaxWidth().padding(end = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier.size(48.dp)
                    .semantics(mergeDescendants = true) {
                        contentDescription = backLabel
                        role = Role.Button
                    }
                    .clickable { dispatch(Action.SettingsPopped) },
                contentAlignment = Alignment.Center,
            ) {
                Glyph(IconId.CHEVRON_LEFT.drawable, tint = colors.fg, followsText = false)
            }
            Text(
                page.title,
                Modifier.padding(vertical = 8.dp).semantics { heading() },
                fontFamily = pixel,
                color = colors.fg,
                fontSize = 20.sp,
                lineHeight = 28.sp,
            )
        }
        Column(
            Modifier.fillMaxWidth()
                .testTag(page.surfaceKey)
                .verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            for (group in page.groups) {
                Column {
                    group.title?.let { title ->
                        Text(
                            title,
                            Modifier.padding(start = 4.dp, top = 8.dp, bottom = 4.dp)
                                .semantics { heading() },
                            color = colors.muted,
                            fontSize = 14.sp,
                        )
                    }
                    Column(
                        Modifier.fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .background(colors.drawer)
                    ) {
                        group.rows.forEachIndexed { index, row ->
                            if (index > 0)
                                HorizontalDivider(
                                    Modifier.padding(start = 16.dp),
                                    thickness = Dp.Hairline,
                                    color = colors.hairline,
                                )
                            SettingRowView(row, dispatch)
                        }
                    }
                }
            }
        }
    }
}
