package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*

@Composable
internal fun AppMenu(
    expanded: Boolean, onDismissRequest: () -> Unit, modifier: Modifier = Modifier,
    offset: DpOffset = DpOffset.Zero, scrollState: ScrollState = rememberScrollState(),
    content: @Composable ColumnScope.() -> Unit,
) {
    DropdownMenu(expanded, onDismissRequest, modifier, offset = offset, scrollState = scrollState,
        shape = MaterialTheme.shapes.large, containerColor = colors.surfaceControl) {
        MaterialTheme(typography = MaterialTheme.typography.copy(labelLarge = styles.ui)) {
            CompositionLocalProvider(LocalContentColor provides colors.text) { content() }
        }
    }
}

@Composable
private fun FilterMenu(close: () -> Unit, content: @Composable (String, (String) -> Unit) -> Unit) {
    var page by remember { mutableStateOf("") }
    AppMenu(true, close, Modifier.width(312.dp), scrollState = remember(page) { ScrollState(0) }) {
        content(page) { page = it }
    }
}

@Composable
fun MenuPage(title: String, back: () -> Unit) {
    DropdownMenuItem({ Text(title, color = colors.text, style = styles.ui) }, back, Modifier.fillMaxWidth(),
        leadingIcon = { PixelIcon("chevron-left", "Back", small = true) })
    HorizontalDivider()
}

@Composable
fun OptionRow(title: String, value: String, inset: Boolean = true, open: () -> Unit) {
    DropdownMenuItem({
        if (largeInterfaceText) Column(Modifier.padding(vertical = Tokens.fib8)) {
            Text(title, color = colors.text, style = styles.ui)
            Text(value, color = colors.textMuted, style = styles.uiSecondary)
        } else Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            Text(title, color = colors.text, style = styles.ui)
            Text(value, Modifier.weight(1f), color = colors.textMuted, maxLines = 1, overflow = TextOverflow.Ellipsis,
                textAlign = androidx.compose.ui.text.style.TextAlign.End, style = styles.uiSecondary)
        }
    }, open, Modifier.fillMaxWidth(), trailingIcon = { PixelIcon("chevron-right", small = true) },
        contentPadding = PaddingValues(horizontal = if (inset) 16.dp else 0.dp))
}

@Composable
fun Option(label: String, checked: Boolean, reverse: Boolean? = null, enabled: Boolean = true, toggle: Boolean = false, pick: () -> Unit) {
    val tick = selectionTick()
    DropdownMenuItem({ Text(label, style = styles.ui, color = if (enabled) colors.text else colors.textMuted) }, {
        if (toggle || !checked || reverse != null) tick()
        pick()
    }, Modifier.fillMaxWidth().semantics { selected = checked }, enabled = enabled, trailingIcon = {
        if (checked) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            if (reverse != null) Text(direction(reverse), color = colors.textMuted, style = styles.uiSecondary)
            SelectionMark()
        }
    })
}

private fun BaseOptions.filterSummary() = filters.values.joinToString { it.ifBlank { "Empty" } }.ifEmpty { "All" }

private fun direction(reverse: Boolean) = if (reverse) "Descending ↑" else "Ascending ↓"

@Composable
private fun <T> Choices(values: Map<T, String>, selected: T, reverse: Boolean? = null, pick: (T) -> Unit) {
    values.forEach { (key, label) ->
        Option(label, key == selected, reverse) { pick(key) }
        if (reverse == null && key == values.keys.first()) HorizontalDivider()
    }
}

@Composable
fun BaseMenu(data: BaseData, options: BaseOptions, writable: Boolean, close: () -> Unit, yaml: () -> Unit) {
    val fields = data.names.indices.associateWith { data.names[it] }
    val sort = mapOf(-1 to "From File") + fields
    val groups = mapOf(-1 to "From File", -2 to "None") + fields
    FilterMenu(close) { page, go ->
        val index = page.toIntOrNull()
        if (page.isNotEmpty()) BaseBack(page, fields, go)
        when (page) {
            "Filter" -> fields.forEach { (i, label) ->
                OptionRow(label, options.filters[i]?.ifEmpty { "Empty" } ?: "All") { go(i.toString()) }
            }
            "Sort By" -> Choices(sort, options.sort, options.descending) {
                options.descending = it == options.sort && !options.descending
                options.sort = it
            }
            "Group By" -> Choices(groups, options.group) {
                if (it != options.group) options.collapsed.clear()
                options.group = it
            }
            "Columns" -> BaseColumns(data, options)
            else -> if (index != null) BaseValues(data, options, index)
            else {
                val find = LocalFind.current
                OptionRow("Filter", options.filterSummary()) { go("Filter") }
                OptionRow("Sort By", sort.getValue(options.sort) + " · " + direction(options.descending)) { go("Sort By") }
                if (data.view.kind != BaseKind.KANBAN) OptionRow("Group By", groups.getValue(options.group)) { go("Group By") }
                OptionRow("Columns", (fields.size - options.hidden.size).toString()) { go("Columns") }
                HorizontalDivider()
                if (options.active) DropdownMenuItem({ Text("Reset", style = styles.ui, color = colors.text) }, { options.reset(); find.close() }, Modifier.fillMaxWidth())
                if (writable) DropdownMenuItem({ Text("Edit the YAML File", style = styles.ui, color = colors.text) }, { close(); yaml() }, Modifier.fillMaxWidth())
            }
        }
    }
}

@Composable
private fun BaseValues(data: BaseData, options: BaseOptions, index: Int) {
    val values = remember(data, index) {
        data.rows.flatMap { it.cells[index].filterValues() }.distinct().sortedWith(String.CASE_INSENSITIVE_ORDER)
    }
    Choices(mapOf<String?, String>(null to "All") + values.associateWith { it.ifBlank { "Empty" } }, options.filters[index]) {
        if (it == null) options.filters.remove(index) else options.filters[index] = it
    }
}

@Composable
private fun BaseColumns(data: BaseData, options: BaseOptions) {
    data.names.forEachIndexed { i, label ->
        Option(label, i !in options.hidden, enabled = i != data.first, toggle = true) {
            if (!options.hidden.remove(i)) options.hidden.add(i)
        }
    }
}

@Composable
private fun BaseBack(page: String, fields: Map<Int, String>, go: (String) -> Unit) {
    val field = fields[page.toIntOrNull()]
    MenuPage(field ?: page) { go(if (field == null) "" else "Filter") }
}
