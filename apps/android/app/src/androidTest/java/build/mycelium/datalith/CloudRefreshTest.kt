package build.mycelium.datalith

import build.mycelium.datalith.core.IndexState
import build.mycelium.datalith.core.start
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.Test

class CloudRefreshTest : CloudFixture() {
    @Test fun unchangedNoteIsVerifiedAfterTheForegroundRefresh() = runBlocking {
        start(context.filesDir.path)
        Folder(open()).use { folder ->
            val catalog = folder.catalog
            catalog.setVerificationPaused(true)
            withTimeout(5000) { while (catalog.state() == IndexState.LOADING) delay(25) }
            assertEquals(IndexState.READY, catalog.state())
            val before = cloud("reads").getInt("count")
            catalog.refresh()
            assertEquals(before, cloud("reads").getInt("count"))
            assertEquals(1uL, catalog.verificationRemaining().remaining)
        }
    }
}
