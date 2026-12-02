package build.mycelium.datalith.native

import android.app.Instrumentation
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.provider.DocumentsContract
import android.view.KeyEvent
import android.view.WindowInsets
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.text.TextLayoutResult
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.workspace.*
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Assume.assumeNotNull
import org.junit.Rule
import org.junit.Test

class NoteModeTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()
    private val vm by lazy {
        ui.runOnUiThread { ViewModelProvider(ui.activity)[Workspace::class.java] }
    }

    private fun icon(label: String) = ui.onNodeWithContentDescription(label)

    private fun await(condition: (WorkspaceState) -> Boolean) {
        ui.waitUntil(15000) { condition(vm.state.value) }
        ui.waitForIdle()
    }

    private fun charPosition(text: String, char: Int): Offset {
        val layouts = mutableListOf<TextLayoutResult>()
        ui.onNodeWithText(text).performSemanticsAction(SemanticsActions.GetTextLayoutResult) {
            assertTrue(it(layouts))
        }
        return layouts.single().getBoundingBox(char).center
    }

    private fun tap(text: String, char: Int, twice: Boolean = false) {
        val point = charPosition(text, char)
        ui.onNodeWithText(text).performTouchInput {
            if (twice) doubleClick(point) else click(point)
        }
    }

    private fun waitForTool(label: String) {
        ui.waitUntil(10000) {
            ui.onAllNodesWithContentDescription(label).fetchSemanticsNodes().isNotEmpty()
        }
        icon(label).assertIsDisplayed()
    }

    private fun accessibilityNode(
        matches: (AccessibilityNodeInfo) -> Boolean
    ): AccessibilityNodeInfo {
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        fun find(node: AccessibilityNodeInfo): AccessibilityNodeInfo? {
            if (matches(node)) return node
            return (0 until node.childCount).firstNotNullOfOrNull { node.getChild(it)?.let(::find) }
        }
        var found: AccessibilityNodeInfo? = null
        ui.waitUntil(5000) {
            found = automation.rootInActiveWindow?.let(::find)
            found != null
        }
        return requireNotNull(found)
    }

    @Test
    fun docsHaveNoEditButtonOrEditHereAction() {
        Core.openDocumentation("Welcome.md")
        await { it.readOnly && it.document?.path == "Welcome.md" }
        val paragraph =
            vm.state.value.document!!
                .blocks
                .first { it.kind == uniffi.datalith_android_ffi.BlockKind.PARAGRAPH }
                .spans
                .joinToString("") { it.text }
        icon("Edit").assertDoesNotExist()
        icon("Share").assertIsDisplayed()
        tap(paragraph, 2, twice = true)
        ui.runOnIdle { assertNull(vm.state.value.editor) }
        val actions =
            ui.onNodeWithText(paragraph).fetchSemanticsNode().config.getOrElse(
                SemanticsActions.CustomActions
            ) {
                emptyList()
            }
        assertFalse(actions.any { it.label == "Edit here" })
    }

    @Test
    fun noteGesturesCaretAndSavedModeTransitions() {
        val grant = InstrumentationRegistry.getArguments().getString("writableTestVault")
        assumeNotNull(grant)
        requireNotNull(grant)
        val context = ui.activity
        val provider = SafProvider(context.contentResolver, Uri.parse(grant))
        val folder = "NoteMode-" + UUID.randomUUID()
        val path = "$folder/First.md"
        val target = "Target-" + UUID.randomUUID()
        val body = "An 🦀 accurate offset"
        val source =
            "# First\n\nAn 🦀 **accurate** offset\n\n[[$target|Visit]] and [Website](https://example.org/)\n\n- [ ] Verify"
        val settings = AppearanceStore(context)
        val defaultEditing = runBlocking { settings.openInEditor() }
        provider.mkdir(folder)
        try {
            provider.save(path, null, source.encodeToByteArray())
            provider.save("$folder/$target.md", null, "# Destination".encodeToByteArray())
            runBlocking { settings.editing(false) }
            Core.dispatch(Action.VaultPicked(grant, provider.vaultName()))
            Core.await { shell, sidebar -> shell.vaultSession != null && sidebar.readOnly == null }
            await { it.vault?.uri == grant }
            ui.runOnIdle { vm.open(path) }
            await { it.document?.path == path && !it.indexing }
            val char = body.indexOf("rate")
            tap(body, char)
            // Wait past the double-tap timeout before checking a deferred single tap.
            ui.mainClock.advanceTimeBy(600)
            icon("Edit").assertIsDisplayed()
            icon("Markdown editor").assertDoesNotExist()

            icon("Verify").assertIsOff().performTouchInput { click() }
            await { it.document?.source?.contains("- [x] Verify") == true && it.editor == null }
            assertTrue(provider.read(path).decodeToString().contains("- [x] Verify"))
            val links = "Visit and Website"
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            val filter =
                IntentFilter(Intent.ACTION_VIEW).apply {
                    addDataScheme("https")
                    addCategory(Intent.CATEGORY_BROWSABLE)
                }
            val monitor =
                instrumentation.addMonitor(filter, Instrumentation.ActivityResult(0, null), true)
            try {
                tap(links, links.indexOf("Website") + 2)
                ui.waitUntil(5000) { monitor.hits == 1 }
            } finally {
                instrumentation.removeMonitor(monitor)
            }
            tap(links, 2)
            await { it.document?.path == "$folder/$target.md" }
            icon("Back").performClick()
            await { it.document?.path == path }

            tap(body, char, twice = true)
            await { it.editor != null }
            val caret = vm.state.value.editor!!.selection
            val expected = source.indexOf("rate")
            assertTrue(
                "Expected caret $expected, got $caret",
                caret.collapsed && kotlin.math.abs(caret.start - expected) <= 1,
            )
            waitForTool("Done")
            icon("Markdown editor").performTextInput("X")
            icon("Done").performClick()
            await { it.editor == null }
            waitForTool("Edit")
            assertTrue(provider.read(path).decodeToString().contains("X"))
            val pen = accessibilityNode { it.contentDescription == "Edit" && it.isClickable }
            assertTrue(pen.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            waitForTool("Read")
            val eye = accessibilityNode { it.contentDescription == "Read" && it.isClickable }
            assertTrue(eye.isEnabled)
            icon("Done").assertDoesNotExist()
            ui.onRoot().performTouchInput {
                swipe(Offset(width * .18f, height * .7f), Offset(width * .88f, height * .7f), 400)
                swipe(Offset(width * .7f, height * .55f), Offset(width * .7f, height * .85f), 400)
            }
            ui.runOnIdle {
                assertFalse(vm.state.value.drawer)
                assertFalse(vm.state.value.search)
                assertNotNull(vm.state.value.editor)
            }
            icon("Markdown editor").performTouchInput { click(Offset(10f, 10f)) }
            waitForTool("Done")
            icon("Markdown editor").performTextInput("Y")
            ui.runOnIdle { context.window.insetsController!!.hide(WindowInsets.Type.ime()) }
            waitForTool("Read")
            icon("Read").performClick()
            await { it.editor == null }
            assertTrue(provider.read(path).decodeToString().contains("Y"))

            val block = accessibilityNode { it.text?.toString() == links }
            val action = block.actionList.single { it.label == "Edit here" }
            assertTrue(block.performAction(action.id))
            await { it.editor != null }
            waitForTool("Done")
            val doc = vm.state.value.document!!.path
            instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
            await { it.editor == null && it.document?.path == doc }
            runBlocking { settings.editing(true) }
            ui.runOnIdle { vm.open("$folder/$target.md") }
            await { it.document?.path == "$folder/$target.md" && it.editor != null }
            waitForTool("Read")
            icon("Done").assertDoesNotExist()
        } finally {
            runBlocking { settings.editing(defaultEditing) }
            Core.openDocumentation()
            await { it.readOnly }
            DocumentsContract.deleteDocument(context.contentResolver, provider.documentUri(folder))
            provider.close()
            runBlocking {
                Prefs(context).rewrite(grant) { p -> p.takeUnless { it.startsWith("$folder/") } }
            }
        }
    }
}
