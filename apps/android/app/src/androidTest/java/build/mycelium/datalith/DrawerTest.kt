package build.mycelium.datalith

import android.util.Log
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class DrawerTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val scale get() = compose.density.density

    private fun swipe(dx: Float, ms: Long, dy: Float = 0f, pause: Long = 0L, reverse: Float = 0f) {
        val start = Offset(if (dx > 0) 48 * scale else 320 * scale, 260 * scale)
        compose.onRoot().performTouchInput {
            down(start)
            val steps = (ms / 10).toInt()
            for (i in 1..steps) moveTo(start + Offset(dx, dy) * (scale * i / steps), 10)
            if (reverse != 0f) {
                for (i in 1..50) moveTo(start + Offset(dx + reverse * i / 50, dy) * scale, 10)
            }
            if (pause > 0) advanceEventTime(pause)
            up()
        }
        compose.waitForIdle()
    }

    private fun render(vault: Vault) {
        val fonts = Fonts(compose.activity)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { Workspace(vault) {} }
            }
        }
        compose.waitForIdle()
    }

    @Test fun directionAndSlop() {
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        try {
            compose.runOnIdle { vault.documentation() }
            compose.waitUntil(10_000) { !vault.busy && vault.current != null }
            render(vault)
            fun expect(open: Boolean, name: String) {
                Log.i("DrawerTest", "$name open=${vault.showFiles}")
                assertEquals(name, open, vault.showFiles)
                val title = compose.onNodeWithText(text(TextKey.FILES))
                if (open) title.assertIsDisplayed() else title.assertDoesNotExist()
            }
            compose.onRoot().performTouchInput {
                swipe(Offset(12 * scale, 260 * scale), Offset(240 * scale, 260 * scale), 200)
            }
            expect(false, "system edge")
            swipe(120f, 160, 120f)
            expect(false, "diagonal")
            swipe(60f, 300, pause = 300)
            expect(false, "paused short")
            swipe(60f, 1000)
            expect(false, "60 dp/s")
            swipe(20f, 100)
            expect(true, "flick")
            swipe(-60f, 300)
            expect(false, "flick back")
            swipe(220f, 600, pause = 300)
            expect(true, "paused long")
            swipe(-220f, 500)
            expect(false, "close")
            swipe(250f, 400, reverse = -40f)
            expect(false, "80 dp/s reversal")
            swipe(60f, 300)
            expect(true, "slow flick")
            compose.runOnIdle { vault.home() }
            compose.waitUntil(5_000) { vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
        }
    }

    @Test fun catchMovingPanel() {
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        try {
            compose.runOnIdle { vault.documentation() }
            compose.waitUntil(10_000) { !vault.busy && vault.current != null }
            render(vault)
            compose.mainClock.autoAdvance = false
            compose.runOnUiThread { vault.showFiles = true }
            compose.mainClock.advanceTimeBy(96)
            val title = compose.onNodeWithText(text(TextKey.FILES))
            val before = title.fetchSemanticsNode().positionInRoot.x
            assertTrue(before < 0f)
            compose.onRoot().performTouchInput {
                down(Offset(280 * scale, 280 * scale))
                // Inject at the sampled instant. Advancing input time also advances the pending spring.
                moveBy(Offset(-24 * scale, 0f), 0)
            }
            compose.mainClock.advanceTimeByFrame()
            val after = title.fetchSemanticsNode().positionInRoot.x
            Log.i("DrawerTest", "catch, dp before=${before / scale} after=${after / scale}")
            assertEquals(-24f, (after - before) / scale, 1f)
            compose.onRoot().performTouchInput { up() }
            compose.mainClock.autoAdvance = true
            compose.waitForIdle()
            compose.runOnIdle { vault.home() }
            compose.waitUntil(5_000) { vault.name.isEmpty() }
        } finally {
            compose.mainClock.autoAdvance = true
            compose.runOnUiThread { vault.close(); scope.cancel() }
        }
    }

    @Test fun drawerFlushesAndKeepsCaret() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val initial = "original"
        val change = "typed "
        folder.create(path, false, initial.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.entries.isNotEmpty() }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            compose.runOnIdle { vault.beginEditing(0) }
            render(vault)
            compose.onNode(hasSetTextAction()).performTextInput(change)
            swipe(60f, 150)
            compose.waitUntil(5_000) { vault.showFiles && !vault.busy }
            assertEquals(change + initial, String(folder.read(path)))
            swipe(-200f, 300)
            assertFalse(vault.showFiles)
            compose.onNode(hasSetTextAction()).assertIsNotFocused()
            assertEquals(change.length, vault.editor?.field?.selection?.start)
            compose.runOnIdle { vault.home() }
            compose.waitUntil(5_000) { vault.name.isEmpty() }
            folder.delete(path, (change + initial).toByteArray())
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
        }
    }
}
