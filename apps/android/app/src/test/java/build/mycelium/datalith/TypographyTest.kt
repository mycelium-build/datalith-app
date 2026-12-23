package build.mycelium.datalith

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TypographyTest {
    @Test fun headingsFollowTheBodyAndKeepThePixelGrid() {
        for (size in 12..64) {
            for (base in listOf(18, 27, 36)) {
                val points = headingSize(base, size.toFloat(), false)
                assertTrue(points >= size)
                assertEquals(0f, points % 9f, 0f)
                assertTrue(headingSize(base - 1, size.toFloat(), true) >= size)
            }
        }
        assertEquals(54f, headingSize(36, 36f, false), 0f)
        assertEquals(45f, headingSize(27, 36f, false), 0f)
    }

    @Test fun physicalGridAfterScaling() {
        for (density in listOf(1f, 1.5f, 2.625f, 3f, 3.5f)) {
            for (body in listOf(14f, 17f, 21.5f, 34f)) {
                for (base in listOf(18, 27, 36)) {
                    val pixels = headingSize(base, body, false, density)
                    assertTrue(pixels >= maxOf(18f, body) * density)
                    assertEquals(0f, pixels % 9f, 0f)
                }
            }
        }
    }

    @Test fun breaksAtFilenameBoundariesOnly() {
        assertEquals("Tour.\ntodotxt", wrapTitle(listOf("Tour.", "todotxt")) { it.length <= 8 })
        assertEquals("A long-\nfile_\nname", wrapTitle(listOf("A ", "long-", "file_", "name")) { it.length <= 8 })
    }
}
