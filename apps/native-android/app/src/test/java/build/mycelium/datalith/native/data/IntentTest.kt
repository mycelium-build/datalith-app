package build.mycelium.datalith.native.data

import build.mycelium.datalith.native.workspace.*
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

    @Test
    fun queueEvictsOldestAndExecutesAnActionOnlyOnce() {
        val events = mutableListOf<String>()
        val queue = ToastQueue()
        val notices =
            (1..4).map {
                Notice(
                    "N$it",
                    label = "Undo",
                    activate = { events += "undo$it" },
                    release = { events += "close$it" },
                )
            }
        notices.forEach(queue::add)
        assertEquals(notices.drop(1), queue.notices.value)
        queue.dismiss(notices[1], true)
        queue.dismiss(notices[1], true)
        assertEquals(listOf("close1", "undo2", "close2"), events)
        assertEquals(8000L, notices.last().duration)
        assertEquals(8000L, Notice("E", ToastKind.Error).duration)
        assertEquals(5000L, Notice("I").duration)
    }
}
