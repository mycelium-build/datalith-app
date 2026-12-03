package build.mycelium.datalith.native.parity

import androidx.compose.ui.graphics.Color
import build.mycelium.datalith.core.EditorStyleRole
import build.mycelium.datalith.native.theme.Palette

// The registry of EditorStyleRole (architecture §12.7): the colour of each run of the source in
// editing, as the old Android editor tinted it. A new role fails this build until it is drawn here.

/** The colour of a run of [role] in the note editor. */
internal fun editorRoleColor(role: EditorStyleRole, palette: Palette): Color =
    when (role) {
        EditorStyleRole.TEXT -> palette.fg
        // Syntax: heading and emphasis marks, list markers, brackets, addresses, fences.
        EditorStyleRole.MARKUP -> palette.muted
        EditorStyleRole.LINK,
        EditorStyleRole.TAG -> palette.accent
        // A front matter value, as the reader's properties.
        EditorStyleRole.PROPERTY -> palette.success
    }
