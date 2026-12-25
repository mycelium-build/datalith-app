package build.mycelium.datalith

import android.view.KeyEvent
import android.view.KeyEvent.*
import android.view.KeyboardShortcutGroup
import android.view.KeyboardShortcutInfo
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.*
import build.mycelium.datalith.core.*

private const val CTRL = META_CTRL_ON
internal const val ALT = CTRL or META_ALT_ON
private const val SHIFT = CTRL or META_SHIFT_ON

internal data class Shortcut(val key: Int, val modifiers: Int, val label: TextKey, val invoke: () -> Unit)

internal class Shortcuts {
    val groups = mutableMapOf<Any, List<Shortcut>>()
    private val consumed = mutableSetOf<Int>()

    fun dispatch(event: KeyEvent): Boolean {
        if (event.action == ACTION_UP) return consumed.remove(event.keyCode)
        if (event.action != ACTION_DOWN) return false
        if (event.repeatCount > 0) return event.keyCode in consumed
        if (!event.isCtrlPressed && event.keyCode != KEYCODE_F1 && event.keyCode != KEYCODE_F2) return false
        val command = groups.values.flatten().singleOrNull {
            event.keyCode == it.key && event.hasModifiers(it.modifiers)
        } ?: return false
        consumed.add(event.keyCode)
        command.invoke()
        return true
    }

    fun help(): KeyboardShortcutGroup {
        val actions = groups.values.flatten().map { KeyboardShortcutInfo(text(it.label), it.key, it.modifiers) }
        return KeyboardShortcutGroup(text(TextKey.APP_NAME), actions)
    }
}

@Composable
internal fun Commands(vault: Vault, actions: MutableList<Shortcut>.() -> Unit) {
    val shortcuts = (LocalActivity.current as? MainActivity)?.shortcuts ?: return
    val owner = remember { Any() }
    val commands = if (vault.busy || vault.searching || vault.conflict || vault.saveError || vault.settings ||
        vault.naming || vault.cell != null || vault.composing && vault.editor == null || vault.error != null) {
        emptyList()
    } else buildList(actions)
    SideEffect { shortcuts.groups[owner] = commands }
    DisposableEffect(shortcuts) { onDispose { shortcuts.groups.remove(owner) } }
}

internal fun MutableList<Shortcut>.bind(key: Int, label: TextKey, modifiers: Int = CTRL, action: () -> Unit) {
    add(Shortcut(key, modifiers, label, action))
}

@Composable
internal fun WorkspaceCommands(vault: Vault, open: () -> Unit) {
    var switching by remember { mutableStateOf(false) }
    if (switching) VaultSwitcher(vault, open) { switching = false }
    val choose = fileActions(vault)
    val dark = vault.preferences.dark(androidx.compose.foundation.isSystemInDarkTheme())
    val file = vault.current
    Commands(vault) {
        if (!vault.composing) {
            bind(KEYCODE_O, TextKey.OPEN_FOLDER) { open() }
            bind(KEYCODE_V, TextKey.VAULTS, ALT) { switching = true }
            bind(KEYCODE_F1, TextKey.OPEN_DOCUMENTATION, 0) { vault.documentation() }
        }
        bind(KEYCODE_D, TextKey.TOGGLE_APPEARANCE, SHIFT) {
            vault.preferences.appearance(if (dark) ThemePreference.LIGHT else ThemePreference.DARK)
        }
        if (vault.name.isEmpty()) return@Commands
        if (!vault.composing) {
            bind(KEYCODE_COMMA, TextKey.SETTINGS) { vault.settings = true }
            bind(KEYCODE_COMMA, TextKey.THEMES, ALT) { vault.settings = true; vault.themes = true }
        }
        bind(KEYCODE_F, TextKey.SEARCH, SHIFT) { vault.showFiles = false; vault.searching = true }
        if (!vault.editing) {
            if (vault.back.isNotEmpty()) bind(KEYCODE_LEFT_BRACKET, TextKey.BACK) { vault.previous() }
            if (vault.forward.isNotEmpty()) bind(KEYCODE_RIGHT_BRACKET, TextKey.FORWARD) { vault.next() }
        }
        if (file != null) bind(KEYCODE_L, TextKey.COPY_PATH) { choose(TextKey.COPY_PATH, file) }
        if (!vault.readOnly && !vault.composing && !vault.creating) {
            if (file?.icon == "todo") bind(KEYCODE_N, TextKey.ADD_TASK) { vault.showFiles = false; vault.beginTask() }
            else bind(KEYCODE_N, TextKey.NEW_NOTE) { choose(TextKey.NEW_NOTE, null) }
            bind(KEYCODE_N, TextKey.NEW_FOLDER, SHIFT) { choose(TextKey.NEW_FOLDER, null) }
            bind(KEYCODE_T, TextKey.NEW_TASKS, ALT) { choose(TextKey.NEW_TASKS, null) }
            bind(KEYCODE_B, TextKey.NEW_BASE, ALT) { choose(TextKey.NEW_BASE, null) }
            if (file != null) {
                bind(KEYCODE_F2, TextKey.RENAME, 0) { choose(TextKey.RENAME, file) }
                bind(KEYCODE_D, TextKey.DUPLICATE) { vault.duplicate(file) }
            }
        }
    }
}
