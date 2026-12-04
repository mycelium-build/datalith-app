package build.mycelium.datalith.native

import android.app.UiAutomation
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import android.view.KeyEvent
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test

class GraphAccessibilityTest {
    @Test
    fun graphNotesHaveLabelsNeighborsAndAnOpenAction() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val ui =
            instrumentation.getUiAutomation(UiAutomation.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES)
        val context = instrumentation.targetContext
        // A link into the documentation needs a vault open: the first run offers only Open folder.
        Core.openDocumentation()
        val intent =
            Intent(
                    Intent.ACTION_VIEW,
                    Uri.parse("datalith://open?vault=Datalith%20Documentation&path=Overview.base"),
                    context,
                    MainActivity::class.java,
                )
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val activity = instrumentation.startActivitySync(intent)
        fun find(
            node: AccessibilityNodeInfo?,
            matches: (AccessibilityNodeInfo) -> Boolean,
        ): AccessibilityNodeInfo? {
            if (node == null || matches(node)) return node
            for (i in 0 until node.childCount) find(node.getChild(i), matches)?.let {
                return it
            }
            return null
        }
        fun await(matches: (AccessibilityNodeInfo) -> Boolean): AccessibilityNodeInfo {
            val end = SystemClock.elapsedRealtime() + 15000
            do {
                find(ui.rootInActiveWindow, matches)?.let {
                    return it
                }
                SystemClock.sleep(120)
            } while (SystemClock.elapsedRealtime() < end)
            val visible = mutableListOf<String>()
            find(ui.rootInActiveWindow) {
                val label = (it.contentDescription ?: it.text)?.toString()
                if (label != null) visible += label.take(60)
                false
            }
            error("Expected node missing. Visible: ${visible.take(30)}")
        }
        fun welcome() = await { it.contentDescription == "Welcome.md, Welcome" }
        try {
            await { it.contentDescription?.matches(Regex("Graph, [0-9]+ notes")) == true }
            val note = welcome()
            val action = note.actionList.single { it.label == "Find neighbors" }
            assertTrue(note.performAction(action.id))
            await {
                it.className == "android.widget.EditText" && it.packageName == context.packageName
            }
            // Escape the finder even when its text input has the IME open.
            instrumentation.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_ESCAPE)
            await { it.contentDescription == "Fit" }
            val target = welcome()
            assertTrue(target.isClickable)
            assertTrue(target.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            await { it.text?.toString() == "Welcome" && it.isHeading }
            fun history(key: Int) {
                val now = SystemClock.uptimeMillis()
                for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) ui
                    .injectInputEvent(
                        KeyEvent(now, now, action, key, 0, KeyEvent.META_ALT_ON),
                        true,
                    )
            }
            history(KeyEvent.KEYCODE_DPAD_LEFT)
            welcome()
            history(KeyEvent.KEYCODE_DPAD_RIGHT)
            await { it.text?.toString() == "Welcome" && it.isHeading }
            val groups = mutableListOf<android.view.KeyboardShortcutGroup>()
            instrumentation.runOnMainSync { activity.onProvideKeyboardShortcuts(groups, null, -1) }
            val shortcuts = groups.single { it.label == "Datalith" }.items
            // The system's list is the core's live shortcuts (`ShellView.shortcuts`).
            val live = Core.app.store.shell.value.shortcuts.map { it.label }
            assertTrue(live.isNotEmpty())
            assertEquals(live, shortcuts.map { it.label.toString() })
        } finally {
            instrumentation.runOnMainSync { activity.finish() }
        }
    }
}
