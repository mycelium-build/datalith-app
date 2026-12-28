package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*

@Composable
fun FilterMenu(close: () -> Unit, content: @Composable (String, (String) -> Unit) -> Unit) {
    var page by remember { mutableStateOf("") }
    DropdownMenu(true, close, Modifier.width(312.dp), scrollState = remember(page) { ScrollState(0) },
        shape = MaterialTheme.shapes.large, containerColor = colors.surfaceControl) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp)) {
            content(page) { page = it }
        }
    }
}

@Composable
fun MenuPage(title: String, back: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = back).heightIn(min = Tokens.rowAndroid),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        PixelIcon("chevron-left", "Back", small = true)
        Text(title, style = styles.uiStrong)
    }
    HorizontalDivider()
}

@Composable
fun OptionRow(title: String, value: String, open: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = open).heightIn(min = Tokens.rowAndroid),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(title, style = styles.ui)
        Text(value, Modifier.weight(1f), color = colors.textMuted, maxLines = 1, overflow = TextOverflow.Ellipsis,
            textAlign = androidx.compose.ui.text.style.TextAlign.End, style = styles.uiSecondary)
        PixelIcon("chevron-right", small = true)
    }
}

@Composable
fun Option(label: String, checked: Boolean, reverse: Boolean? = null, enabled: Boolean = true, toggle: Boolean = false, pick: () -> Unit) {
    val tick = selectionTick()
    Row(Modifier.fillMaxWidth().semantics { selected = checked }.clickable(enabled) {
        if (toggle || !checked || reverse != null) tick()
        pick()
    }.heightIn(min = Tokens.rowAndroid), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(30.dp)) { if (checked) PixelIcon("check", tint = colors.accent, small = true) }
        Text(label, Modifier.weight(1f), color = if (enabled) colors.text else colors.textMuted)
        if (checked && reverse != null) Text(direction(reverse), color = colors.textMuted, style = styles.uiSecondary)
    }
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
fun TaskFilters(options: TaskOptions, rows: List<TaskRow>, close: () -> Unit) {
    val sort = mapOf(TextKey.FILE_ORDER to "File order", TextKey.PRIORITY to "Priority", TextKey.DATE to "Created",
        TextKey.DUE_DATE to "Due Date", TextKey.DESCRIPTION to "Description", TextKey.PROJECT to "Project",
        TextKey.CONTEXT to "Context")
    val projects = rows.tags("+")
    val contexts = rows.tags("@")
    FilterMenu(close) { page, go ->
        if (page.isNotEmpty()) MenuPage(page) { go("") }
        when (page) {
            "Project" -> Choices(mapOf("" to "All") + projects.associateWith { it }, options.project) { options.project = it }
            "Context" -> Choices(mapOf("" to "All") + contexts.associateWith { it }, options.context) { options.context = it }
            "Due Date" -> Choices(Deadline.entries.associateWith { it.label }, options.due) { options.due = it }
            "Sort By" -> Choices(sort, options.sort, options.reverse) {
                options.reverse = options.sort == it && !options.reverse
                options.sort = it
            }
            else -> {
                TaskSegments(options)
                if (projects.isNotEmpty()) OptionRow("Project", options.project.ifEmpty { "All" }) { go("Project") }
                if (contexts.isNotEmpty()) OptionRow("Context", options.context.ifEmpty { "All" }) { go("Context") }
                OptionRow("Due Date", options.due.label) { go("Due Date") }
                HorizontalDivider()
                OptionRow("Sort By", sort.getValue(options.sort) + " · " + direction(options.reverse)) { go("Sort By") }
                if (options.active) TextButton(options::reset) { Text("Reset") }
            }
        }
    }
}

@Composable
private fun TaskSegments(options: TaskOptions) {
    val tick = selectionTick()
    Text("Show", style = styles.uiSecondary, color = colors.textMuted)
    val states = listOf(TextKey.ALL, TextKey.INCOMPLETE, TextKey.COMPLETED)
    Segments(listOf("All", "To Do", "Done"), states.indexOf(options.status)) { options.status = states[it] }
    Text("Priority", style = styles.uiSecondary, color = colors.textMuted)
    Row(verticalAlignment = Alignment.CenterVertically) {
        priorities.forEach { p ->
            val active = p == options.priority
            TextButton({ if (!active) tick(); options.priority = p }, Modifier.weight(1f),
                contentPadding = PaddingValues(0.dp), colors = ButtonDefaults.textButtonColors(
                    containerColor = if (active) colors.accent else colors.surfaceSunken,
                    contentColor = if (active) colors.textOnAccent else priorityColor(p))) {
                Text(p.ifEmpty { "All" })
            }
            if (p.isEmpty()) VerticalDivider(Modifier.padding(horizontal = 6.dp).height(24.dp))
        }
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
                if (options.active) TextButton({ options.reset(); find.close() }) { Text("Reset") }
                if (writable) TextButton({ close(); yaml() }) { Text("Edit the YAML File") }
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
