package build.mycelium.datalith.native

import android.os.ParcelFileDescriptor
import android.util.Log
import android.view.View
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Test

/**
 * S7A: frame pacing on the 120-node parity graph (`fixtures/parity/vault-extra/parity/graph`).
 * It runs when the fixture was pushed first, with spaces in names as `_`:
 * `scripts/mobile/push-parity-graph.sh`. The pacing is in logcat, tag `DatalithGraph`, one line
 * per burst of motion: the layout settling, then a node dragged for two seconds.
 */
class GraphPacingTest {
    private val source = "/data/local/tmp/parity-graph"

    private fun read(command: String): ByteArray =
        ParcelFileDescriptor.AutoCloseInputStream(
                InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command)
            )
            .use { it.readBytes() }

    @Test
    fun theParityGraphSettlesAndFollowsADrag() {
        val names = read("ls $source/nodes").decodeToString().lines().filter { it.endsWith(".md") }
        assumeTrue("push the parity graph to $source", names.size == 120)
        // A real activity: a compose test rule would drive the frames with its virtual clock.
        val scenario = ActivityScenario.launch(MainActivity::class.java)
        var cacheDir: File? = null
        scenario.onActivity { cacheDir = it.cacheDir }
        Core.show("sidebar")
        Core.await { shell, sidebar ->
            shell.vaultSession != null && sidebar.readOnly == null && !sidebar.loading
        }
        val root =
            File(cacheDir!!, "parity-walk").walk().first {
                it.name == "Datalith Documentation" && File(it, "Welcome.md").exists()
            }
        val nodes = File(root, "parity/graph/nodes").apply { mkdirs() }
        // One at a time: the folder watcher drops events from a burst of 120 new files.
        for (name in names) {
            File(nodes, name.replace('_', ' ')).writeBytes(read("cat $source/nodes/$name"))
            Thread.sleep(40)
        }
        File(root, "parity/graph/Graph.base").writeBytes(read("cat $source/Graph.base"))
        Core.dispatch(Action.DrawerSettled(false))
        val end = System.currentTimeMillis() + 60000
        while (Core.app.core.graph()?.model()?.nodes?.size != 120) {
            check(System.currentTimeMillis() < end) {
                "the parity graph has ${Core.app.core.graph()?.model()?.nodes?.size} nodes"
            }
            // Write again the notes the folder watcher missed.
            val shown = Core.app.core.graph()?.model()?.nodes?.map { it.path }?.toSet().orEmpty()
            for (name in names) {
                val note = File(nodes, name.replace('_', ' '))
                if ("parity/graph/nodes/${note.name}" !in shown) note.appendText("\n")
            }
            Core.dispatch(Action.FileOpened("Welcome.md"))
            Core.dispatch(Action.FileOpened("parity/graph/Graph.base"))
            Thread.sleep(3000)
        }
        val session = Core.app.core.graph()!!
        assertEquals(120, session.model().nodes.size)
        Log.i("DatalithGraph", "opened the 120-node graph")
        Thread.sleep(30000)
        // Drag the first node for two seconds: the layout moves around it.
        val canvas = IntArray(2)
        var density = 1f
        scenario.onActivity { activity ->
            activity.window.decorView.findViewWithTag<View>("graph.canvas").getLocationOnScreen(canvas)
            density = activity.resources.displayMetrics.density
        }
        val frame = session.frame(0f)
        val x = (canvas[0] + frame.centers[0] * density).toInt()
        val y = (canvas[1] + frame.centers[1] * density).toInt()
        read("input swipe $x $y ${x + 200} ${y + 150} 2000")
        Thread.sleep(32000)
        scenario.close()
    }
}
