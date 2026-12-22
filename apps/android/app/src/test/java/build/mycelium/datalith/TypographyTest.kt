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
}
