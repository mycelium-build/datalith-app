package build.mycelium.datalith

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Before

internal const val ACCESS = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
internal val cloudTree = android.provider.DocumentsContract.buildTreeDocumentUri(CloudDocuments.AUTHORITY, "root")

abstract class CloudFixture {
    protected val context = InstrumentationRegistry.getInstrumentation().targetContext
    internal val journal = FileJournal(File(context.noBackupFilesDir, "provider-journal"), cloudTree)
    protected val old = "First".toByteArray()
    protected val next = "Second".toByteArray()

    protected fun cloud(method: String) = requireNotNull(context.contentResolver.call(cloudTree, method, null, null))

    protected fun open() = SafProvider(context, cloudTree).also { files ->
        check(files.writable)
        files.list()
    }

    @Before fun prepareCloud() {
        val grant = Intent().setClassName(InstrumentationRegistry.getInstrumentation().context.packageName,
            CloudGrant::class.java.name).addFlags(Intent.FLAG_INCLUDE_STOPPED_PACKAGES)
        val ready = CountDownLatch(1)
        context.sendOrderedBroadcast(grant, null, object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) { if (resultCode == 1) ready.countDown() }
        }, null, 0, null, null)
        check(ready.await(5, TimeUnit.SECONDS))
        context.contentResolver.takePersistableUriPermission(cloudTree, ACCESS)
        journal.finish()
        cloud("reset")
    }

    @After fun releaseCloud() {
        journal.finish()
        val resolver = context.contentResolver
        if (resolver.persistedUriPermissions.any { it.uri == cloudTree }) {
            resolver.releasePersistableUriPermission(cloudTree, ACCESS)
        }
    }
}
