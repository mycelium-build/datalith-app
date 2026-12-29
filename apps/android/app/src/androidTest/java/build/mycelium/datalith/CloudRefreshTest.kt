package build.mycelium.datalith

import android.app.Application
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.IndexState
import build.mycelium.datalith.core.start
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.Test

class CloudRefreshTest : CloudFixture() {
    @Test fun refreshingListsEachDirectoryOnce() = runBlocking {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        check(RecentFolders(context).last == null)
        val picker = FolderPicker(context.applicationContext as Application)
        try {
            instrumentation.runOnMainSync { picker.open(cloudTree) }
            withTimeout(5000) { while (picker.loading) delay(25) }
            val folder = checkNotNull(picker.folder)
            withTimeout(5000) { while (folder.catalog.state() == IndexState.LOADING) delay(25) }
            cloud("arrive")
            val before = cloud("listings").getInt("count")
            instrumentation.runOnMainSync { picker.refresh() }
            withTimeout(5000) { while (folder.catalogRevision == 0) delay(25) }
            assertTrue("Arrival.md" in folder.files)
            assertEquals(1, cloud("listings").getInt("count") - before)
        } finally {
            instrumentation.runOnMainSync { picker.remove(cloudTree) }
        }
    }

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
