package build.mycelium.datalith.native.parity

import android.view.KeyEvent
import build.mycelium.datalith.core.Shortcut
import build.mycelium.datalith.core.ShortcutKey
import build.mycelium.datalith.core.ShortcutScope
import build.mycelium.datalith.core.shortcuts
import java.util.Locale

// The generic renderer of the core's shortcut table (capability `Shortcuts`): how its keys read as
// Android key events. The core's primary modifier is Ctrl here.

/** The core's shortcut table: the keys of a focused control's scope. */
object Keys {
    private val table: List<Shortcut> by lazy { shortcuts(Locale.getDefault().toLanguageTag()) }

    /** The bindings of [scope]: a focused control's own keys. */
    fun scope(scope: ShortcutScope): List<Shortcut> = table.filter { it.scope == scope }
}

/** The Android key codes of this binding's key. */
fun Shortcut.keyCodes(): List<Int> =
    when (val key = key) {
        is ShortcutKey.Character -> {
            val c = key.character.firstOrNull() ?: ' '
            if (c in 'a'..'z') listOf(KeyEvent.KEYCODE_A + (c - 'a'))
            else if (c in '0'..'9') listOf(KeyEvent.KEYCODE_0 + (c - '0'))
            else if (c == ',') listOf(KeyEvent.KEYCODE_COMMA)
            else emptyList()
        }
        ShortcutKey.Escape -> listOf(KeyEvent.KEYCODE_ESCAPE)
        ShortcutKey.Return -> listOf(KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER)
        ShortcutKey.Up -> listOf(KeyEvent.KEYCODE_DPAD_UP)
        ShortcutKey.Down -> listOf(KeyEvent.KEYCODE_DPAD_DOWN)
        ShortcutKey.Left -> listOf(KeyEvent.KEYCODE_DPAD_LEFT)
        ShortcutKey.Right -> listOf(KeyEvent.KEYCODE_DPAD_RIGHT)
    }

/** The meta state of this binding's modifiers, for the system's shortcut list. */
fun Shortcut.metaState(): Int =
    (if (primary) KeyEvent.META_CTRL_ON else 0) or
        (if (shift) KeyEvent.META_SHIFT_ON else 0) or
        (if (alt) KeyEvent.META_ALT_ON else 0)

/** Whether [event] is this binding's key with exactly its modifiers. */
fun Shortcut.matches(event: KeyEvent): Boolean =
    event.keyCode in keyCodes() &&
        event.isCtrlPressed == primary &&
        event.isShiftPressed == shift &&
        event.isAltPressed == alt &&
        !event.isMetaPressed
