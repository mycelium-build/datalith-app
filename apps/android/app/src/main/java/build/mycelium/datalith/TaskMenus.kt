package build.mycelium.datalith

import androidx.compose.foundation.layout.Box
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import build.mycelium.datalith.core.*

class TaskOptions {
    var filter by mutableStateOf(TextKey.ALL)
    var letter by mutableStateOf("")
    var sort by mutableStateOf(TextKey.FILE_ORDER)
    var reverse by mutableStateOf(false)
    var query by mutableStateOf("")
    var search by mutableStateOf(false)
    val collapsed = mutableStateListOf<ULong>()
    var deletion by mutableStateOf<TaskDeletion?>(null)
    val active get() = filter != TextKey.ALL || query.isNotEmpty()
    val label get() = listOf(text(filter), letter, query).filter { it.isNotBlank() }.joinToString(" ")

    fun list(source: String) = tasksCollapsed(source, filter, letter, sort, reverse, query,
        if (active) emptyList() else collapsed.toList())
    fun reset() {
        filter = TextKey.ALL
        letter = ""
        query = ""
        sort = TextKey.FILE_ORDER
        reverse = false
        search = false
    }
}

@Composable
fun TaskMenus(options: TaskOptions, top: () -> Unit) {
    var menu by remember { mutableStateOf<TextKey?>(null) }
    fun apply(change: () -> Unit) {
        change()
        menu = null
        top()
    }
    Box {
        IconButton({ menu = TextKey.FILTER }, Modifier.named(TextKey.FILTER).semantics { stateDescription = options.label }) {
            Pixel("funnel", tint = if (options.active) rgba(colors().accent) else LocalContentColor.current)
        }
        DropdownMenu(menu == TextKey.FILTER, { menu = null }) {
            Choice(TextKey.SEARCH_LIST, options.search) { apply { options.search = !options.search; options.query = "" } }
            listOf(TextKey.ALL, TextKey.INCOMPLETE, TextKey.COMPLETED).forEach {
                Choice(it, it == options.filter) { apply { options.filter = it; options.letter = "" } }
            }
            listOf("A", "B", "C", "D", "E").forEach {
                Choice(TextKey.PRIORITY, options.letter == it, " $it") {
                    apply { options.filter = TextKey.PRIORITY; options.letter = it }
                }
            }
        }
    }
    Box {
        IconButton({ menu = TextKey.SORT }, Modifier.named(TextKey.SORT).semantics { stateDescription = text(options.sort) }) {
            Pixel("arrow-down-a-z")
        }
        DropdownMenu(menu == TextKey.SORT, { menu = null }) {
            listOf(TextKey.FILE_ORDER, TextKey.PRIORITY, TextKey.DATE, TextKey.DESCRIPTION, TextKey.PROJECT, TextKey.CONTEXT).forEach {
                Choice(it, options.sort == it) { apply { options.sort = it } }
            }
            Choice(TextKey.REVERSE, options.reverse) { apply { options.reverse = !options.reverse } }
        }
    }
}

@Composable
private fun Choice(key: TextKey, selected: Boolean, suffix: String = "", action: () -> Unit) {
    SelectableDropdownMenuItem(selected, action, { Text(text(key) + suffix) }, MenuDefaults.itemShapes(),
        selectedLeadingIcon = { Pixel("check", Tokens.iconSm) })
}
