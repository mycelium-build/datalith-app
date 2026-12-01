package build.mycelium.datalith.native.shell

import android.view.KeyEvent.*
import build.mycelium.datalith.native.workspace.FileAction
import build.mycelium.datalith.native.workspace.Workspace

// Fixed Android counterparts of the desktop secondary/alt bindings.
internal enum class Shortcut(val label: String, val key: Int, val modifiers: Int) {
    Note("New note", KEYCODE_N, META_CTRL_ON),
    Folder("New folder", KEYCODE_N, META_CTRL_ON or META_SHIFT_ON),
    Search("Search", KEYCODE_F, META_CTRL_ON),
    VaultSearch("Search vault", KEYCODE_F, META_CTRL_ON or META_SHIFT_ON),
    Recents("Recent files", KEYCODE_P, META_CTRL_ON),
    Bold("Bold", KEYCODE_B, META_CTRL_ON),
    Italic("Italic", KEYCODE_I, META_CTRL_ON),
    Link("Insert link", KEYCODE_K, META_CTRL_ON),
    Edit("Toggle editing", KEYCODE_E, META_CTRL_ON),
    Dismiss("Close", KEYCODE_ESCAPE, 0),
    Back("Back", KEYCODE_DPAD_LEFT, META_ALT_ON),
    Forward("Forward", KEYCODE_DPAD_RIGHT, META_ALT_ON),
    Settings("Settings", KEYCODE_COMMA, META_CTRL_ON);

    fun invoke(vm: Workspace): Boolean {
        val s = vm.state.value
        if (s.settings || s.sheet != null || s.vault == null) return false
        when (this) {
            Note,
            Folder -> {
                if (s.readOnly) return false
                vm.name(if (this == Note) FileAction.Note else FileAction.Folder, "")
            }
            Search,
            VaultSearch,
            Recents -> {
                if (s.drawer) vm.drawer(false)
                if (s.editor != null) vm.done()
                vm.search(true)
            }
            Bold,
            Italic,
            Link -> {
                if (s.editor == null || s.document?.base != null) return false
                when (this) {
                    Bold -> vm.format("**", "**")
                    Italic -> vm.format("*", "*")
                    else -> vm.format("[", "]()")
                }
            }
            Edit -> {
                val doc = s.document ?: return false
                if (s.readOnly || (doc.base == null && !doc.path.endsWith(".md", true)))
                    return false
                if (s.editor != null) vm.done() else vm.startEdit(0)
            }
            Dismiss ->
                if (s.search) vm.search(false) else if (s.drawer) vm.drawer(false) else return false
            Back,
            Forward -> vm.history(this == Forward)
            Settings -> vm.settings()
        }
        return true
    }
}
