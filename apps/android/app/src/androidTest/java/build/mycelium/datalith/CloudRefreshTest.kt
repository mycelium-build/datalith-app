package build.mycelium.datalith

import android.app.Application
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.IndexState
import build.mycelium.datalith.core.start
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.After
import org.junit.Before
import org.junit.Test

class CloudRefreshTest : CloudFixture() {
    @Before fun startCore() {
        start(context.filesDir.path)
    }

    @After fun flushRecentFolders() {
        // Instrumentation can exit before the removal from Recents reaches disk.
        assertTrue(context.getSharedPreferences("folder", Application.MODE_PRIVATE).edit().commit())
    }

    @Test fun reopeningWhileIndexingReusesTheScanButChecksForNewFiles() = runBlocking {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        check(RecentFolders(context).last == null)
        cloud("slowReads")
        val app = context.applicationContext as Application
        val owner = ViewModelStore()
        val factory = ViewModelProvider.AndroidViewModelFactory(app)
        lateinit var first: FolderPicker
        instrumentation.runOnMainSync {
            first = ViewModelProvider(owner, factory)[FolderPicker::class.java]
            first.open(cloudTree)
        }
        withTimeout(5000) { while (first.loading) delay(25) }
        val original = checkNotNull(first.folder)
        assertEquals(IndexState.LOADING, original.catalog.state())
        instrumentation.runOnMainSync { owner.clear() }
        cloud("arrive")
        lateinit var second: FolderPicker
        instrumentation.runOnMainSync { second = FolderPicker(app) }
        try {
            withTimeout(8000) { while (second.loading) delay(25) }
            val reopened = checkNotNull(second.folder)
            assertSame(original.catalog, reopened.catalog)
            assertTrue("Arrival.md" in reopened.files)
            withTimeout(5000) { while (reopened.catalog.state() == IndexState.LOADING) delay(25) }
            assertEquals(IndexState.READY, reopened.catalog.state())
        } finally {
            instrumentation.runOnMainSync { second.remove(cloudTree) }
        }
    }

    @Test fun foregroundRefreshSurvivesCreatingANoteDuringIndexing() = runBlocking {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        check(RecentFolders(context).last == null)
        cloud("slowReads")
        val picker = FolderPicker(context.applicationContext as Application)
        try {
            instrumentation.runOnMainSync { picker.open(cloudTree) }
            withTimeout(5000) { while (picker.loading) delay(25) }
            val folder = checkNotNull(picker.folder)
            withTimeout(5000) { while (folder.catalog.awaitingListing()) delay(25) }
            cloud("arrive")
            instrumentation.runOnMainSync { picker.refresh() }
            assertEquals(IndexState.LOADING, folder.catalog.state())
            val path = folder.vault.createItem("", build.mycelium.datalith.core.TextKey.NEW_NOTE, "Local")
            folder.refresh()
            assertTrue(path in folder.files)
            withTimeout(12000) { while (folder.catalogRevision == 0) delay(25) }
            assertTrue(path in folder.files)
            assertTrue("Arrival.md" in folder.files)
            assertEquals("New", folder.vault.readText("Arrival.md"))
        } finally {
            instrumentation.runOnMainSync { picker.remove(cloudTree) }
        }
    }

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
