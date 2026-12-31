@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.TaskRow
import build.mycelium.datalith.core.TextKey

private enum class FilterPage(val title: String) {
    Project("Project"), Context("Context"), Due("Due Date"), Sort("Sort By")
}

private val taskSorts = mapOf(
    TextKey.FILE_ORDER to "File Order", TextKey.PRIORITY to "Priority", TextKey.DATE to "Created",
    TextKey.DUE_DATE to "Due Date", TextKey.DESCRIPTION to "Description", TextKey.PROJECT to "Project",
    TextKey.CONTEXT to "Context"
)
private val taskStates = mapOf(TextKey.ALL to "All", TextKey.INCOMPLETE to "To Do", TextKey.COMPLETED to "Done")

@Composable
fun TaskFilters(options: TaskOptions, rows: List<TaskRow>, close: () -> Unit) {
    var page by remember { mutableStateOf<FilterPage?>(null) }
    val projects = remember(rows) { rows.tags("+") }
    val contexts = remember(rows) { rows.tags("@") }
    ModalBottomSheet(close, sheetState = expandedSheet(), containerColor = colors.surface,
        properties = ModalBottomSheetProperties(shouldDismissOnBackPress = page == null)) {
        BackHandler(page != null) { page = null }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            Column(Modifier.heightIn(max = maxHeight * .84f).padding(horizontal = Tokens.marginAndroid)) {
                FilterHeader(page, options) { page = null }
                Spacer(Modifier.height(Tokens.fib8))
                key(page) {
                    when (page) {
                        FilterPage.Project -> FilterChoices(listOf("") + projects, options.project,
                            { it.ifEmpty { "All" } }) { options.project = it }
                        FilterPage.Context -> FilterChoices(listOf("") + contexts, options.context,
                            { it.ifEmpty { "All" } }) { options.context = it }
                        FilterPage.Due -> FilterChoices(Deadline.entries, options.due, { it.label }) { options.due = it }
                        FilterPage.Sort -> FilterChoices(taskSorts.keys.toList(), options.sort,
                            taskSorts::getValue, options.reverse) {
                            options.reverse = options.sort == it && !options.reverse
                            options.sort = it
                        }
                        null -> FilterOverview(options, projects.isNotEmpty(), contexts.isNotEmpty()) { page = it }
                    }
                }
            }
        }
    }
}

@Composable
private fun FilterHeader(page: FilterPage?, options: TaskOptions, back: () -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = Tokens.barAndroid), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
        if (page != null) {
            FilledTonalIconButton(back, Modifier.offset(x = (-4).dp)) {
                PixelIcon("chevron-left", "Back to filters", small = true)
            }
        }
        Text(page?.title ?: "Filter", Modifier.weight(1f).semantics { heading() }, style = styles.uiSection)
        if (page == null) {
            FilledTonalButton(options::reset, enabled = options.active, contentPadding = PaddingValues(horizontal = 16.dp),
                colors = ButtonDefaults.filledTonalButtonColors(containerColor = MaterialTheme.colorScheme.primaryContainer,
                    contentColor = colors.textSelected.readableOn(MaterialTheme.colorScheme.primaryContainer))) {
                PixelIcon("undo", small = true)
                Spacer(Modifier.width(6.dp))
                Text("Reset")
            }
        }
    }
}

@Composable
private fun FilterOverview(options: TaskOptions, projects: Boolean, contexts: Boolean, open: (FilterPage) -> Unit) {
    val links = buildList {
        if (projects) add(FilterPage.Project to options.project)
        if (contexts) add(FilterPage.Context to options.context)
        add(FilterPage.Due to options.due.takeUnless { it == Deadline.All }?.label.orEmpty())
    }
    LazyColumn(contentPadding = PaddingValues(bottom = 10.dp)) {
        item {
            FilterGroup("Show", taskStates.values.toList(), taskStates.getValue(options.status)) { label ->
                options.status = taskStates.entries.first { it.value == label }.key
            }
            FilterGroup("Priority", priorities, options.priority, { priorityColor(it).readableOn(colors.surfaceControl) }) { options.priority = it }
        }
        itemsIndexed(links) { index, (page, value) ->
            if (index > 0) Spacer(Modifier.height(ListItemDefaults.SegmentedGap))
            FilterLink(page, value.ifEmpty { "All" }, value.isNotEmpty(), index, links.size, open)
        }
        item {
            Spacer(Modifier.height(8.dp))
            val sort = taskSorts.getValue(options.sort) + if (options.reverse) " ↑" else " ↓"
            FilterLink(FilterPage.Sort, sort, options.reverse || options.sort != TextKey.FILE_ORDER, 0, 1, open,
                if (options.reverse) "Descending" else "Ascending")
        }
    }
}

@Composable
private fun FilterLink(page: FilterPage, value: String, active: Boolean, index: Int, count: Int,
    open: (FilterPage) -> Unit, direction: String? = null) {
    SegmentedListItem(onClick = { open(page) }, shapes = ListItemDefaults.segmentedShapes(index, count),
        modifier = Modifier.semantics { if (direction != null) stateDescription = direction },
        colors = ListItemDefaults.segmentedColors(containerColor = colors.surfaceControl, contentColor = colors.text),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            FlowRow(Modifier.weight(1f), horizontalArrangement = Arrangement.SpaceBetween,
                itemVerticalAlignment = Alignment.CenterVertically) {
                Text(page.title, Modifier.padding(end = Tokens.fib8), style = styles.ui)
                Text(value, color = if (active) colors.textSelected.readableOn(colors.surfaceControl) else colors.textMuted,
                    style = styles.uiSecondary, fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal)
            }
            PixelIcon("chevron-right", small = true, tint = colors.textMuted)
        }
    }
}

@Composable
private fun FilterGroup(title: String, values: List<String>, current: String,
    ink: @Composable (String) -> Color = { colors.text }, select: (String) -> Unit) {
    val tick = selectionTick()
    val choose = { value: String -> if (current != value) { tick(); select(value) } }
    Text(title, Modifier.padding(bottom = 6.dp), style = styles.uiSecondary, color = colors.textMuted)
    Row(Modifier.fillMaxWidth().padding(bottom = 14.dp).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
        FilterToggle(title, "All", current == values.first(), Modifier.width(64.dp),
            ToggleButtonShapes(CircleShape, CircleShape, CircleShape), colors.text) { choose(values.first()) }
        ConnectedChoices(title, values.drop(1), current, ink, choose = choose)
    }
}

@Composable
internal fun ConnectedChoices(title: String, values: List<String>, current: String,
    ink: @Composable (String) -> Color, label: (String) -> String = { it }, choose: (String) -> Unit) {
    ButtonGroup(overflowIndicator = { ButtonGroupDefaults.OverflowIndicator(it) },
        modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)) {
        values.forEachIndexed { index, value ->
            customItem(buttonGroupContent = {
                val shapes = when (index) {
                    0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                    values.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                    else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                }
                val source = remember { MutableInteractionSource() }
                FilterToggle(title, label(value), current == value, Modifier.weight(1f).animateWidth(source), shapes, ink(value), source) {
                    choose(value)
                }
            }, menuContent = { menu ->
                DropdownMenuItem({ Text(label(value)) }, { choose(value); menu.dismiss() })
            })
        }
    }
}

@Composable
private fun FilterToggle(title: String, value: String, active: Boolean, modifier: Modifier,
    shapes: ToggleButtonShapes, ink: Color, source: MutableInteractionSource? = null, select: () -> Unit) {
    ToggleButton(checked = active, onCheckedChange = { select() }, interactionSource = source, shapes = shapes,
        modifier = modifier.heightIn(min = Tokens.rowAndroid).semantics {
            role = Role.RadioButton
            selected = active
            contentDescription = if (title.isEmpty()) value else "$title, $value"
        }, contentPadding = PaddingValues(0.dp),
        colors = ToggleButtonDefaults.colors(containerColor = colors.surfaceControl, contentColor = ink,
            checkedContainerColor = colors.accent, checkedContentColor = colors.textOnAccent)) {
        Text(value, Modifier.clearAndSetSemantics {})
    }
}

@Composable
private fun <T> FilterChoices(values: List<T>, current: T, label: (T) -> String, reverse: Boolean? = null, choose: (T) -> Unit) {
    val tick = selectionTick()
    val offset = if (reverse == null) 1 else 0
    LazyColumn(Modifier.selectableGroup(), contentPadding = PaddingValues(bottom = 10.dp)) {
        itemsIndexed(values) { index, item ->
            val checked = current == item
            if (index > 0) Spacer(Modifier.height(if (index == offset) 8.dp else ListItemDefaults.SegmentedGap))
            SegmentedListItem(selected = checked, onClick = {
                if (!checked || reverse != null) tick()
                choose(item)
            }, shapes = if (index < offset) ListItemDefaults.segmentedShapes(0, 1)
                else ListItemDefaults.segmentedShapes(index - offset, values.size - offset),
                colors = ListItemDefaults.segmentedColors(containerColor = colors.surfaceControl, contentColor = colors.text,
                    selectedContainerColor = colors.surfaceControl, selectedContentColor = colors.text),
                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 6.dp)) {
                Row(Modifier.fillMaxWidth().heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.width(30.dp)) { if (checked) SelectionMark() }
                    FlowRow(Modifier.weight(1f), horizontalArrangement = Arrangement.SpaceBetween,
                        itemVerticalAlignment = Alignment.CenterVertically) {
                        Text(label(item), Modifier.padding(end = Tokens.fib8), style = styles.ui)
                        if (checked && reverse != null) Text(if (reverse) "Descending ↑" else "Ascending ↓",
                            color = colors.textMuted, style = styles.uiSecondary)
                    }
                }
            }
        }
    }
}
