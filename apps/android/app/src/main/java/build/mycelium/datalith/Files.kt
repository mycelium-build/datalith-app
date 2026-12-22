package build.mycelium.datalith

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.text.style.TextOverflow
import build.mycelium.datalith.core.*

fun visibleEntries(entries: List<Entry>, expanded: Collection<String>): List<Entry> {
    val children = entries.groupBy { it.parent }
    fun visit(parent: String): List<Entry> = children[parent].orEmpty().flatMap {
        if (it.folder && it.path in expanded) listOf(it) + visit(it.path) else listOf(it)
    }
    return visit("")
}

@Composable
fun Files(vault: Vault, open: () -> Unit, settings: () -> Unit) {
    var switcher by remember { mutableStateOf(false) }
    var create by remember { mutableStateOf(false) }
    var kind by remember { mutableStateOf<TextKey?>(null) }
    val fonts = LocalFonts.current
    val link = rgba(colors().textLink)
    Column(Modifier.fillMaxSize().padding(horizontal = Tokens.space4)) {
        Text(text(TextKey.FILES), Modifier.padding(vertical = Tokens.space6, horizontal = Tokens.space2), style = fonts.title())
        LazyColumn(Modifier.weight(1f)) {
            items(visibleEntries(vault.entries, vault.expanded), key = { it.path }) { item ->
                val expanded = item.path in vault.expanded
                val selected = vault.current == item
                val toggle = {
                    if (expanded) vault.expanded.remove(item.path) else vault.expanded.add(item.path)
                    true
                }
                Surface(modifier = Modifier.animateItem().semantics {
                    if (item.folder) {
                        if (expanded) collapse(action = toggle) else expand(action = toggle)
                    }
                }, selected = selected, enabled = item.folder || item.readable, shape = RectangleShape,
                    color = if (selected) rgba(colors().selection) else Color.Transparent,
                    contentColor = if (selected) link else rgba(colors().text),
                    onClick = {
                        if (!item.folder) vault.select(item)
                        else toggle()
                    }) {
                    Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid + Tokens.space1)
                        .padding(horizontal = Tokens.space3).padding(start = Tokens.iconMd * item.path.count { it == '/' }),
                        verticalAlignment = Alignment.CenterVertically) {
                        Pixel(if (expanded) "folder-open" else item.icon, tint = link)
                        Text(item.title, Modifier.padding(start = Tokens.space3).weight(1f), style = fonts.body())
                        if (item.folder) Pixel(if (expanded) "chevron-down" else "chevron-right", Tokens.iconSm, link)
                    }
                }
            }
        }
        HorizontalDivider(color = rgba(colors().hairline))
        Row(Modifier.fillMaxWidth().padding(vertical = Tokens.space2), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) {
                Row(Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid).clickable { switcher = true },
                    verticalAlignment = Alignment.CenterVertically) {
                    Pixel("folder", tint = link)
                    Text(vault.name, Modifier.weight(1f).padding(horizontal = Tokens.space2), maxLines = 2,
                        overflow = TextOverflow.Ellipsis, style = fonts.body())
                    Column {
                        Pixel("chevron-up", Tokens.iconSm, link)
                        Pixel("chevron-down", Tokens.iconSm, link)
                    }
                }
                DropdownMenu(switcher, { switcher = false }) {
                    DropdownMenuItem({ Text(text(TextKey.HOME)) }, { switcher = false; vault.close() })
                    vault.recents.forEach {
                        DropdownMenuItem({ Text(it.name) }, { switcher = false; vault.open(it.tree) })
                    }
                    DropdownMenuItem({ Text(text(TextKey.OPEN_FOLDER)) }, { switcher = false; open() })
                    DropdownMenuItem({ Text(text(TextKey.OPEN_DOCUMENTATION)) }, { switcher = false; vault.documentation() })
                }
            }
            Box {
                IconButton({ create = true }, Modifier.named(TextKey.CREATE), enabled = !vault.readOnly) { Pixel("plus") }
                DropdownMenuPopup(create, { create = false },
                    popupPositionProvider = MenuDefaults.rememberDropdownMenuPopupPositionProvider(MenuAnchorPosition.Above)) {
                    DropdownMenuGroup(MenuDefaults.groupShapes()) {
                        mapOf(TextKey.NEW_NOTE to "note", TextKey.NEW_FOLDER to "folder", TextKey.NEW_TASKS to "todo",
                            TextKey.NEW_BASE to "base").forEach { (type, icon) ->
                            DropdownMenuItem({ Text(text(type)) }, { create = false; kind = type }, leadingIcon = { Pixel(icon) })
                        }
                    }
                }
            }
            IconButton(settings, Modifier.named(TextKey.SETTINGS)) { Pixel("gear") }
        }
    }
    kind?.let { type ->
        InputDialog(type, TextKey.CREATE, { kind = null }, { childName(type, it) != null }) { vault.create(type, it) }
    }
}

@Composable
fun InputDialog(key: TextKey, action: TextKey, close: () -> Unit, valid: (String) -> Boolean, submit: (String) -> Unit) {
    var value by remember { mutableStateOf("") }
    AlertDialog(onDismissRequest = close, title = { Text(text(key)) },
        text = { OutlinedTextField(value, { value = it }, singleLine = true, shape = RectangleShape) },
        confirmButton = { TextButton({ submit(value); close() }, enabled = valid(value)) { Text(text(action)) } },
        dismissButton = { TextButton(close) { Text(text(TextKey.CANCEL)) } })
}
