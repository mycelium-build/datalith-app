package build.mycelium.datalith.native

import android.accessibilityservice.AccessibilityServiceInfo
import android.app.UiAutomation
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.native.data.CoverCache
import build.mycelium.datalith.native.data.DOCUMENTATION_KEY
import build.mycelium.datalith.native.data.VaultRepository
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class IntentAccessibilityTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context: Context
        get() = instrumentation.targetContext

    @Test
    fun actionToastUsesEightSecondsAndPausesForScreenReaderFocus() {
        val ui =
            instrumentation.getUiAutomation(UiAutomation.FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES)
        val manager =
            context.getSystemService(android.view.accessibility.AccessibilityManager::class.java)
        val readerActive =
            manager.isTouchExplorationEnabled &&
                manager
                    .getEnabledAccessibilityServiceList(AccessibilityServiceInfo.FEEDBACK_SPOKEN)
                    .isNotEmpty()
        // A vault open, so the first run's own Open folder is not on screen.
        Core.openDocumentation()
        val activity =
            instrumentation.startActivitySync(
                Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        try {
            val view =
                Intent(
                    Intent.ACTION_VIEW,
                    Uri.parse("datalith://open?vault=FocusFixture&path=Note.md"),
                    context,
                    MainActivity::class.java,
                )
            instrumentation.runOnMainSync { activity.startActivity(view) }
            fun action(): AccessibilityNodeInfo? {
                val root = ui.rootInActiveWindow ?: return null
                fun find(node: AccessibilityNodeInfo): AccessibilityNodeInfo? {
                    if (
                        node.text?.contains("Open folder") == true ||
                            node.contentDescription?.contains("Open folder") == true
                    )
                        return node
                    for (i in 0 until node.childCount) {
                        val match = node.getChild(i)?.let(::find)
                        if (match != null) return match
                    }
                    return null
                }
                return find(root)
            }
            val until = SystemClock.elapsedRealtime() + 15000
            while (action() == null && SystemClock.elapsedRealtime() < until) SystemClock.sleep(120)
            val button = requireNotNull(action()) { "Toast action missing from accessibility tree" }
            if (readerActive) {
                assertTrue(button.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
                SystemClock.sleep(8500)
                val focused = requireNotNull(action()) { "Toast expired with screen reader focus" }
                assertTrue(focused.isAccessibilityFocused)
                assertTrue(
                    focused.performAction(AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS)
                )
                SystemClock.sleep(8100)
            } else {
                SystemClock.sleep(5400)
                assertNotNull("Action toast expired at the ordinary toast timeout", action())
                SystemClock.sleep(2800)
            }
            assertNull(action())
        } finally {
            instrumentation.runOnMainSync { activity.finish() }
        }
    }

    @Suppress("DEPRECATION")
    @Test
    fun sharedMarkdownCarriesMatchingReadableStreamAndText() = runBlocking {
        Core.openDocumentation()
        val session = requireNotNull(Core.app.store.shell.value.vaultSession)
        val repo =
            VaultRepository(
                DOCUMENTATION_KEY,
                Core.app.store.sidebar.value.vaultName,
                true,
                null,
                requireNotNull(Core.app.core.legacyAndroidVault(session)),
                CoverCache(java.io.File(context.cacheDir, "cover-thumbnails")),
            )
        try {
            val path = "Basics.md"
            val source = repo.text(path)
            val intent = repo.share(context, path)
            assertEquals(Intent.ACTION_SEND, intent.action)
            assertEquals(path, intent.getStringExtra(Intent.EXTRA_SUBJECT))
            assertEquals(source, intent.getStringExtra(Intent.EXTRA_TEXT))
            val uri = requireNotNull(intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
            assertEquals(uri, intent.clipData?.getItemAt(0)?.uri)
            assertTrue(intent.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)
            assertEquals(
                source,
                context.contentResolver.openInputStream(uri)!!.bufferedReader().use {
                    it.readText()
                },
            )
        } finally {
            repo.close()
        }
    }
}
