package build.mycelium.datalith

import android.app.Application
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.Test

class CloudOpeningTest : CloudFixture() {
    @Test fun anOfflineProviderDoesNotMeanTheFolderWasRemoved() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        check(RecentFolders(context).last == null) { "Run with no vault open" }
        cloud("offline")
        val picker = FolderPicker(context.applicationContext as Application)
        instrumentation.runOnMainSync { picker.open(cloudTree) }
        runBlocking { withTimeout(5000) { while (picker.loading) delay(25) } }
        assertNotNull(picker.failure)
        assertFalse(picker.failure.orEmpty().contains("found", ignoreCase = true))
    }
}
