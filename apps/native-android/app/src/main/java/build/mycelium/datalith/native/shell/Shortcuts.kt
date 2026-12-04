package build.mycelium.datalith.native.shell

import android.view.KeyEvent.*
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.ShellView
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
    Link("Wiki link", KEYCODE_K, META_CTRL_ON),
    Edit("Toggle editing", KEYCODE_E, META_CTRL_ON),
    Dismiss("Close", KEYCODE_ESCAPE, 0),
    Back("Back", KEYCODE_DPAD_LEFT, META_ALT_ON),
    Forward("Forward", KEYCODE_DPAD_RIGHT, META_ALT_ON),
    Settings("Settings", KEYCODE_COMMA, META_CTRL_ON);

    /** Runs the shortcut; file actions are the core's commands, which decide when they apply. */
    fun invoke(vm: Workspace, shell: ShellView): Boolean {
        val s = vm.state.value
        if (shell.settings.isNotEmpty() || shell.sheet != null || s.vault == null) return false
        when (this) {
            Note,
            Folder -> {
                if (s.readOnly) return false
                vm.dispatch(
                    Action.Command(
                        if (this == Note) CommandId.FILE_NEW_NOTE else CommandId.FILE_NEW_FOLDER
                    )
                )
            }
            Search,
            VaultSearch,
            Recents -> {
                if (s.drawer) vm.drawer(false)
                if (
                    vm.document.value.body is DocumentBody.NoteEditing ||
                        vm.document.value.body is DocumentBody.BaseDefinition
                )
                    vm.done()
                vm.search(true)
            }
            // The note editor's own keys (its field catches Ctrl+B, I, K, Z): listed here for the
            // shortcut overlay only.
            Bold,
            Italic,
            Link -> return false
            Edit ->
                when {
                    // A note: the core's Edit and Read, which decide when they apply.
                    vm.document.value.body is DocumentBody.NoteEditing -> vm.done()
                    vm.document.value.body is DocumentBody.NoteReading ->
                        vm.dispatch(Action.Command(CommandId.NOTE_EDIT))
                    vm.document.value.body is DocumentBody.BaseDefinition -> vm.done()
                    vm.document.value.body is DocumentBody.Base ->
                        vm.dispatch(Action.Command(CommandId.BASE_EDIT_DEFINITION))
                    else -> return false
                }
            Dismiss -> if (s.search || s.drawer) vm.dispatch(Action.Dismiss) else return false
            Back,
            Forward ->
                vm.dispatch(
                    Action.Command(if (this == Forward) CommandId.NAV_FORWARD else CommandId.NAV_BACK)
                )
            Settings -> vm.dispatch(Action.Command(CommandId.SETTINGS_OPEN))
        }
        return true
    }
}
