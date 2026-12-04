package build.mycelium.datalith.native

import android.app.Application
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.*
import androidx.activity.compose.*
import androidx.activity.viewModels
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import androidx.lifecycle.*
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import build.mycelium.datalith.core.ClipDraft
import build.mycelium.datalith.core.ClipVault
import build.mycelium.datalith.core.SharedInput
import build.mycelium.datalith.core.VaultAccess
import build.mycelium.datalith.core.clipDraft
import build.mycelium.datalith.core.clipFolders
import build.mycelium.datalith.core.clipRemember
import build.mycelium.datalith.core.clipSave
import build.mycelium.datalith.core.clipStart
import build.mycelium.datalith.core.clipView
import build.mycelium.datalith.native.app.DatalithApp
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.parity.ClipScreen
import kotlinx.coroutines.*

/**
 * Share-in (§11, decision 15): the core makes the clip, lists the folders, saves the note in the
 * desktop Clipper's format and remembers the destination; this only reaches the vaults' grants.
 */
class ClipModel(app: Application) : AndroidViewModel(app) {
    private val core = app as DatalithApp
    val theme = core.store.theme
    private val dataDir = java.io.File(app.filesDir, "core").path
    /** The last failure, shown in the sheet. */
    var failure by mutableStateOf<String?>(null)
        private set

    var vaults by mutableStateOf<List<ClipVault>?>(null)
        private set

    var vault by mutableStateOf<ClipVault?>(null)
        private set

    var folder by mutableStateOf("")
    var saving by mutableStateOf(false)
        private set

    var saved by mutableStateOf<Pair<ClipVault, String>?>(null)
        private set

    init {
        viewModelScope.launch {
            try {
                // The core's recent vaults this app can still write to.
                val (start, writable) =
                    withContext(Dispatchers.IO) {
                        clipStart(dataDir) to
                            app.contentResolver.persistedUriPermissions
                                .filter { it.isReadPermission && it.isWritePermission }
                                .mapTo(HashSet()) { it.uri.toString() }
                    }
                val choices = start.vaults.filter { it.grant in writable }
                vault = choices.find { it.grant == start.grant } ?: choices.firstOrNull()
                folder = if (vault?.grant == start.grant) start.folder else ""
                vaults = choices
            } catch (e: Exception) {
                vaults = emptyList()
                fail(e)
            }
        }
    }

    private fun access(v: ClipVault) =
        VaultAccess.Provider(
            SafProvider(getApplication<Application>().contentResolver, Uri.parse(v.grant)),
            true,
        )

    suspend fun folders(v: ClipVault) = withContext(Dispatchers.IO) { clipFolders(access(v)) }

    fun select(v: ClipVault, path: String) {
        vault = v
        folder = path
    }

    fun fail(e: Exception) {
        failure = e.localizedMessage ?: e.toString()
    }

    fun save(title: String, draft: ClipDraft) {
        val destination = vault ?: return
        if (saving || saved != null || title.isBlank()) return
        val path = folder
        saving = true
        viewModelScope.launch {
            try {
                val result =
                    withContext(Dispatchers.IO) {
                        clipSave(access(destination), path, title, draft).also {
                            clipRemember(dataDir, destination.grant, path)
                        }
                    }
                saved = destination to result
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                fail(e)
            } finally {
                saving = false
            }
        }
    }
}

class ClipActivity : ComponentActivity() {
    private val vm: ClipModel by viewModels()

    @OptIn(ExperimentalMaterial3Api::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent.action != Intent.ACTION_SEND || intent.type != "text/plain") {
            finish()
            return
        }
        enableEdgeToEdge()
        val now = System.currentTimeMillis()
        val clip =
            clipDraft(
                SharedInput(
                    intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty(),
                    intent.getStringExtra(Intent.EXTRA_SUBJECT),
                    null,
                    "",
                    "",
                    "",
                ),
                now,
                java.util.TimeZone.getDefault().getOffset(now) / 60_000,
            )
        val locale = resources.configuration.locales[0].toLanguageTag()
        setContent {
            val theme by vm.theme.collectAsStateWithLifecycle(context = kotlinx.coroutines.Dispatchers.Main)
            val settings = theme
            build.mycelium.datalith.native.shell.AdaptiveWindow(this@ClipActivity) {
                DatalithTheme(settings) {
                    ClipScreen(
                        vm,
                        clip,
                        locale,
                        window,
                        open = { vault, path ->
                            val uri =
                                Uri.Builder()
                                    .scheme("datalith")
                                    .authority("open")
                                    .appendQueryParameter("vault", vault.name)
                                    .appendQueryParameter("path", path)
                                    .build()
                            startActivity(
                                Intent(Intent.ACTION_VIEW, uri, this@ClipActivity, MainActivity::class.java)
                                    .addFlags(
                                        Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
                                    )
                            )
                            finish()
                        },
                        openApp = {
                            startActivity(
                                Intent(this@ClipActivity, MainActivity::class.java)
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                            )
                            finish()
                        },
                        close = { finish() },
                    )
                }
            }
        }
    }
}
