package build.mycelium.datalith.native.ui.settings

import android.content.res.AssetManager
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.ui.note.ReadOnlyBlock
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.datalith_android_ffi.Block
import uniffi.datalith_android_ffi.renderStaticMarkdown

internal data class Notice(
    val name: String,
    val sections: List<String> = emptyList(),
    val file: String? = null,
)

private val assetHeading = Regex("^### (.+)$", RegexOption.MULTILINE)
private val licenseHeading = Regex("^### (.+)\n\nSPDX identifier:", RegexOption.MULTILINE)
private val dependency = Regex("^- `([^`]+)` ([^ ]+) — .+$", RegexOption.MULTILINE)

// The manifest groups dependencies by identical license text. Keep references
// to those shared sections until the reader actually opens a component.
internal fun parseNotices(manifest: String): List<Notice> {
    val result = mutableListOf<Notice>()
    val assets = manifest.substringBefore("\n## Bundled asset license texts")
    fun sections(text: String, pattern: Regex, visit: (String, String) -> Unit) {
        val headers = pattern.findAll(text).toList()
        headers.forEachIndexed { index, m ->
            visit(
                m.groupValues[1],
                text
                    .substring(
                        m.range.first,
                        headers.getOrNull(index + 1)?.range?.first ?: text.length,
                    )
                    .trimEnd(),
            )
        }
    }
    sections(assets, assetHeading) { name, section ->
        val file =
            section.lineSequence().first { it.startsWith("- License text: ") }.substringAfter(": ")
        val info =
            section
                .lineSequence()
                .drop(1)
                .filterNot { it.startsWith("- License text: ") }
                .joinToString("\n")
                .trim()
        result.add(Notice(name, listOf(info), file))
    }
    val byComponent = sortedMapOf<String, MutableList<String>>(String.CASE_INSENSITIVE_ORDER)
    sections(manifest.substringAfter("\n## License texts\n"), licenseHeading) { title, section ->
        val head = section.substringBefore("\n```")
        val text = section.substringAfter("\n```\n").substringBeforeLast("\n```")
        val body = "## $title\n\n$text"
        for (m in dependency.findAll(head)) {
            val name = m.groupValues[1]
            val parts = byComponent.getOrPut(name) { mutableListOf() }
            parts.add(m.value.removePrefix("- "))
            if (body !in parts) parts.add(body)
        }
    }
    val assetsWithDependencies =
        result.map { asset ->
            asset.copy(sections = asset.sections + byComponent.remove(asset.name).orEmpty())
        }
    return assetsWithDependencies + byComponent.map { (name, sections) -> Notice(name, sections) }
}

internal suspend fun loadNotices(assets: AssetManager) =
    withContext(Dispatchers.IO) {
        assets.open("THIRD-PARTY-NOTICES.md").bufferedReader().use { parseNotices(it.readText()) }
    }

@Composable
internal fun NoticesList(notices: List<Notice>?, open: (String) -> Unit) {
    LazyColumn(contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp)) {
        items(notices.orEmpty(), key = { it.name }) { entry ->
            SettingRow(entry.name, chevron = true, modifier = Modifier.background(colors.drawer)) {
                open(entry.name)
            }
            DividerLine()
        }
    }
}

@Composable
internal fun NoticeDetail(notice: Notice) {
    val assets = LocalContext.current.assets
    val blocks by
        produceState<List<Block>>(emptyList(), notice) {
            value =
                withContext(Dispatchers.IO) {
                    val license =
                        notice.file?.let { file ->
                            assets.open(file).bufferedReader().use { it.readText() }
                        }
                    renderStaticMarkdown(
                        (notice.sections + listOfNotNull(license)).joinToString("\n\n")
                    )
                }
        }
    LazyColumn(
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        items(blocks) { ReadOnlyBlock(it) }
    }
}
