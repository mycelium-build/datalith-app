package build.mycelium.datalith.native.app

import android.content.Context
import android.net.Uri
import android.util.Log
import build.mycelium.datalith.core.Platform
import build.mycelium.datalith.core.PlatformException
import build.mycelium.datalith.core.VaultAccess
import build.mycelium.datalith.native.data.SafProvider
import java.time.LocalDate

/**
 * The services only Android gives the core (architecture §2.2): a vault grant is a persisted SAF
 * tree URI, served through [SafProvider]. Called from the core's IO lanes, never from Main.
 */
class AndroidPlatform(private val context: Context, private val changed: () -> Unit) : Platform {
    /** The grant the core holds open, with its provider: one at a time (§6). */
    class Live(val grant: String, val provider: SafProvider)

    @Volatile
    var live: Live? = null
        private set

    override fun resolveVault(grant: String): VaultAccess {
        val uri = Uri.parse(grant)
        val permission =
            context.contentResolver.persistedUriPermissions.firstOrNull {
                it.uri == uri && it.isReadPermission
            } ?: throw PlatformException.Failed(grant)
        val provider = SafProvider(context.contentResolver, uri)
        // A provider has no file watcher: its content observers report outside changes.
        provider.listen(changed)
        live = Live(grant, provider)
        return VaultAccess.Provider(provider, permission.isWritePermission)
    }

    override fun releaseVault(grant: String) {
        val current = live ?: return
        if (current.grant != grant) return
        live = null
        current.provider.close()
    }

    override fun today(): String = LocalDate.now().toString()

    /**
     * Asked only for a folder vault, which Android never opens: a SAF provider reads a document
     * through its own stream, downloading it if it must, and reports no "not local" state.
     */
    override fun download(paths: List<String>): List<String> = emptyList()

    /** The core's lines on opening a vault, in logcat: `adb logcat -s DatalithVault`. */
    override fun log(message: String) {
        Log.i("DatalithVault", message)
    }
}
