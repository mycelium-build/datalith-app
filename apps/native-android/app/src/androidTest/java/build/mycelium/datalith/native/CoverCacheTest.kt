package build.mycelium.datalith.native

import android.graphics.Bitmap
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.native.data.CoverCache
import java.io.ByteArrayOutputStream
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class CoverCacheTest {
    @Test
    fun changingCellSizeUsesThePreviousCoverUntilTheExactPixelsAreReady() = runBlocking {
        val dir =
            Files.createTempDirectory(
                    InstrumentationRegistry.getInstrumentation().targetContext.cacheDir.toPath(),
                    "cover-test",
                )
                .toFile()
        try {
            val cache = CoverCache(dir)
            val source = Bitmap.createBitmap(480, 320, Bitmap.Config.ARGB_8888)
            val png =
                ByteArrayOutputStream().use {
                    source.compress(Bitmap.CompressFormat.PNG, 100, it)
                    it.toByteArray()
                }
            assertNull(cache.preview("cover.png", 240))
            val large = cache.load("cover.png", "vault/version", 240) { png }
            assertNotNull(large)
            assertSame(large, cache.preview("cover.png", 64))
            val small = cache.load("cover.png", "vault/version", 64) { png }
            assertEquals(64, small?.width)
            assertSame(small, cache.preview("cover.png", 64))
            assertSame(large, cache.preview("cover.png", 240))
        } finally {
            dir.deleteRecursively()
        }
        Unit
    }
}
