package build.mycelium.datalith

import org.junit.Assert.*
import org.junit.Test

class CloudLoadingTest : CloudFixture() {
    @Test fun listingWaitsForNotificationWithoutCancellingTheDownload() {
        cloud("loading")
        val files = open()
        assertFalse(cloud("cancelled").getBoolean("closed"))
        assertArrayEquals(old, files.read("Note.md"))
        cloud("loading")
        files.write("Note.md", old, next)
        assertFalse(cloud("cancelled").getBoolean("closed"))
        assertArrayEquals(next, files.read("Note.md"))
    }
}
