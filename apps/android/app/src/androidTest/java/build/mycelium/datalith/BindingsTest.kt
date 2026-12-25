package build.mycelium.datalith

import androidx.test.platform.app.InstrumentationRegistry
import com.sun.jna.Structure
import dalvik.system.PathClassLoader
import java.util.concurrent.Callable
import java.util.concurrent.CyclicBarrier
import java.util.concurrent.Executors
import org.junit.Assert.assertEquals
import org.junit.Test

/** Declared in another order than its memory layout, which gives JNA the most to sort. */
@Structure.FieldOrder("h", "g", "f", "e", "d", "c", "b", "a")
class Fields : Structure() {
    @JvmField var a = 8L
    @JvmField var b = 7L
    @JvmField var c = 6L
    @JvmField var d = 5L
    @JvmField var e = 4L
    @JvmField var f = 3L
    @JvmField var g = 2L
    @JvmField var h = 1L
}

/** Before JNA 5.18.1, two first uses at once could drop a field of a structure until the app restarted. */
class BindingsTest {
    @Test fun installedVersionMatchesTheWorkspace() {
        val app = InstrumentationRegistry.getInstrumentation().targetContext
        val version = app.packageManager.getPackageInfo(app.packageName, 0).versionName
        assertEquals(build.mycelium.datalith.core.workspaceVersion(), version)
    }

    /** A copy of [Fields] that JNA has not measured yet. */
    private fun unusedFields(): Class<*> {
        val context = InstrumentationRegistry.getInstrumentation().context
        val name = Fields::class.java.name
        return object : PathClassLoader(context.applicationInfo.sourceDir, javaClass.classLoader) {
            override fun loadClass(wanted: String, resolve: Boolean): Class<*> =
                if (wanted == name) findLoadedClass(wanted) ?: findClass(wanted) else super.loadClass(wanted, resolve)
        }.loadClass(name)
    }

    @Test fun structuresKeepEveryFieldWhenFirstUsedFromTwoThreads() {
        val threads = Executors.newFixedThreadPool(2)
        val written = (1..300).flatMap {
            val constructor = unusedFields().getConstructor()
            val barrier = CyclicBarrier(2)
            val use = Callable {
                barrier.await()
                val fields = constructor.newInstance() as Structure
                fields.write()
                fields.pointer.getLongArray(0, fields.size() / Long.SIZE_BYTES).toList()
            }
            threads.invokeAll(listOf(use, use)).map { result ->
                runCatching { result.get() }.getOrElse { it.cause.toString() }
            }
        }
        threads.shutdown()
        assertEquals(mapOf((1L..8L).toList() to written.size), written.groupingBy { it }.eachCount())
    }
}
