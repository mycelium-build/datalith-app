package build.mycelium.datalith.native

import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.core.SurfaceId
import build.mycelium.datalith.core.parityWalk
import build.mycelium.datalith.native.app.DatalithApp
import build.mycelium.datalith.native.parity.key
import android.os.ParcelFileDescriptor.AutoCloseInputStream
import android.os.ParcelFileDescriptor.AutoCloseOutputStream
import kotlin.concurrent.thread
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/** The tag prefixes of settings content inside a surface (`SettingControl`). */
private val CONTENT = listOf("theme.variant.", "licence.")

/** Where the shell user keeps the report: Gradle's pullParityReport fetches it after uninstall. */
private const val DIR = "/data/local/tmp/datalith-parity"

/** The parity walk (architecture §12.7): every walk state, and per surface what the app shows. */
@OptIn(ExperimentalTestApi::class)
class ParityWalkTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    private fun items(surface: SurfaceId): List<Triple<String, String?, Boolean>> {
        val found = ui.onAllNodes(hasTestTag(surface.key), useUnmergedTree = true).fetchSemanticsNodes()
        fun walk(node: SemanticsNode): List<SemanticsNode> = listOf(node) + node.children.flatMap(::walk)
        return found.firstOrNull()?.children.orEmpty().flatMap(::walk).mapNotNull { node ->
            val tag = node.config.getOrNull(SemanticsProperties.TestTag) ?: return@mapNotNull null
            // A settings page's lists (theme cards, licences) are its content, not entries.
            if (CONTENT.any(tag::startsWith)) return@mapNotNull null
            val label = node.config.getOrNull(SemanticsProperties.ContentDescription)?.firstOrNull()
            Triple(tag, label, SemanticsProperties.Disabled !in node.config)
        }
    }

    @Test
    fun everyStepShowsItsCatalogEntries() {
        val app = ui.activity.application as DatalithApp
        val report = JSONArray()
        val mismatches = mutableListOf<String>()
        for (step in parityWalk()) {
            val before = app.store.shell.value
            val shownBefore = app.store.document.value
            ui.runOnIdle { app.dispatch(Action.ParityShow(step.key)) }
            runCatching {
                ui.waitUntil(3000) {
                    app.store.shell.value !== before || app.store.document.value !== shownBefore
                }
            }
            val expected = step.surfaces.associate { it.surface to it.items.map { item -> Triple(item.key, item.label, item.enabled) } }
            fun shown() = step.surfaces.associate { it.surface to items(it.surface) }
            if (SurfaceId.VAULT_ROW in expected) runCatching {
                // A recent vault's actions are its long-press menu.
                ui.waitUntilAtLeastOneExists(hasTestTag("sheet.vaults.recent"), 10000)
                ui.onAllNodesWithTag("sheet.vaults.recent").onFirst().performTouchInput { longClick() }
            }
            runCatching { ui.waitUntil(10000) { shown() == expected } }
            // The step's screen is the one presented (content screens from S2: empty, a note in
            // reading or editing, an image), by its catalog key.
            fun presented() =
                ui.onAllNodesWithTag(step.screen.key, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
            runCatching { ui.waitUntil(10000) { presented() } }
            if (!presented()) mismatches += "${step.key}: screen ${step.screen.key} not shown"
            ui.waitForIdle()
            val actual = shown()
            if (actual != expected) mismatches += "${step.key}: expected $expected, shown $actual"
            // The keyboard bar replaces the content bar while a note is edited with the keyboard up
            // (S3): the one the step does not list is not on screen either.
            if (step.screen == ScreenId.NOTE_EDITING)
                for (bar in listOf(SurfaceId.KEYBOARD_BAR, SurfaceId.CONTENT_BAR))
                    if (bar !in expected && ui.onAllNodesWithTag(bar.key, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
                        mismatches += "${step.key}: ${bar.key} shown, not in the step"
            // A wiki link being typed: the core's suggestions are drawn in the keyboard bar, in
            // place of the keys (note.editing.suggestions).
            if (SurfaceId.KEYBOARD_BAR in expected) {
                val suggestions = app.store.keyboard.value.suggestions
                for (suggestion in suggestions) {
                    val chip = hasText(suggestion.label) and hasAnyAncestor(hasTestTag(SurfaceId.KEYBOARD_BAR.key))
                    if (ui.onAllNodes(chip, useUnmergedTree = true).fetchSemanticsNodes().isEmpty())
                        mismatches += "${step.key}: suggestion ${suggestion.label} not in the keyboard bar"
                }
                if (step.key == "note.editing.suggestions" && suggestions.isEmpty())
                    mismatches += "${step.key}: no suggestions"
            }
            report.put(JSONObject().put("key", step.key).put("screen", step.screen.name).put("surfaces", JSONArray(step.surfaces.map { surface ->
                JSONObject().put("surface", surface.key).put("items", JSONArray(actual.getValue(surface.surface).map { (key, label, enabled) ->
                    JSONObject().put("key", key).put("label", label).put("enabled", enabled)
                }))
            })))
        }
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        AutoCloseInputStream(automation.executeShellCommand("mkdir -p $DIR")).use { it.readBytes() }
        val (output, input) = automation.executeShellCommandRw("tee $DIR/android.json")
        val drain = thread { AutoCloseInputStream(output).use { it.readBytes() } }
        AutoCloseOutputStream(input).use { it.write(JSONObject().put("platform", "android").put("steps", report).toString(2).toByteArray()) }
        drain.join()
        assertEquals(emptyList<String>(), mismatches)
    }
}
