package build.mycelium.datalith.native.data

import java.time.LocalDateTime
import org.junit.Assert.*
import org.junit.Test

class IntentTest {
    private val now = LocalDateTime.of(2026, 12, 1, 8, 30)

    @Test
    fun clipsPreserveTextAndFormatLinks() {
        val plain = "First line\n  second line "
        assertEquals(Clip("First line", plain, null, "2026-12-01"), makeClip(plain, null, now))
        val link = makeClip("https://example.com/a\nrest", "Page", now)
        assertEquals("[Page](https://example.com/a)\n\nrest", link.body)
        assertEquals("https://example.com/a", link.source)
        assertEquals("Clip 2026-12-01 08.30", makeClip("", null, now).title)
    }
}
