package build.mycelium.datalith

import android.content.SharedPreferences
import androidx.compose.runtime.*
import androidx.core.content.edit
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Only a confirmed save advances the expected bytes, even if typing continued during I/O. */
class Draft(val page: Page, cursor: Int, private val local: SharedPreferences? = null) {
    var source by mutableStateOf(page.source)
        private set
    var start by mutableIntStateOf(cursor)
    var end by mutableIntStateOf(cursor)
    var error by mutableStateOf<VaultException?>(null)
    var finishing by mutableStateOf(false)
    val canAutosave get() = !finishing && error !is VaultException.Conflict
    private val lock = Mutex()

    private val key = "note/" + page.entry.path
    private val base = "original/" + page.entry.path

    private val writes: MobileDraftWrites

    init {
        val pending = local?.getString(key, null)
        val original = if (pending == null) null else local.getString(base, null)
        writes = MobileDraftWrites(original ?: page.source)
        if (pending != null) {
            val decision = writes.reconcile(page.source, pending)
            if (decision == DraftReconciliation.SAVED) clearLocal()
            else {
                if (decision == DraftReconciliation.CONFLICT) error = VaultException.Conflict()
                source = pending
                start = cursor.coerceAtMost(source.length)
                end = start
            }
        }
    }

    fun clearLocal() { local?.edit { remove(key); remove(base) } }

    private fun checkpoint() {
        val expected = writes.checkpoint(source)
        if (expected == null) clearLocal()
        else local?.edit { putString(key, source); putString(base, expected) }
    }

    fun change(value: String) {
        source = value
        checkpoint()
    }

    suspend fun save(write: suspend (String, String) -> Unit) = lock.withLock {
        val next = source
        val expected = writes.begin(next) ?: return@withLock
        withContext(NonCancellable) {
            write(expected, next)
            writes.confirm()
            error = null
            checkpoint()
        }
    }

    suspend fun checkForChanges(folder: Folder): Boolean = lock.withLock {
        try {
            val attempted = writes.pending()
            val current = withContext(Dispatchers.IO) {
                if (attempted != null) folder.provider?.retryUpload(page.entry.path, attempted.expected, attempted.data)
                folder.vault.readText(page.entry.path)
            }
            if (writes.reconcile(current, source) == DraftReconciliation.CONFLICT) throw VaultException.Conflict()
            checkpoint()
            error = null
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e as? VaultException ?: VaultException.Unavailable()
            false
        }
    }

    suspend fun flush(folder: Folder): Boolean {
        if (error is VaultException.Conflict) return false
        if (writes.pending() != null && !checkForChanges(folder)) return false
        return try {
            save { previous, next ->
                withContext(Dispatchers.IO) {
                    try {
                        folder.vault.save(page.entry.path, previous, next)
                    } catch (e: VaultException.Conflict) {
                        val current = folder.vault.readText(page.entry.path)
                        when (writes.reconcile(current, next)) {
                            DraftReconciliation.SAVED -> Unit
                            DraftReconciliation.RETRY -> throw VaultException.Unavailable()
                            DraftReconciliation.CONFLICT -> throw e
                        }
                    }
                }
            }
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e as? VaultException ?: VaultException.Unavailable()
            false
        }
    }
}

private val frontMatter = Regex("""\A\uFEFF?---[ \t]*\r?\n(?s:.*?)(?m:^(?:---|\.\.\.)[ \t]*(?:\r?\n|\z))""")

fun bodyStart(source: String): Int = frontMatter.find(source)?.range?.last?.plus(1)
    ?: if (source.startsWith('\uFEFF')) 1 else 0

fun listEnter(text: CharSequence?, start: Int, end: Int): Boolean =
    start >= 0 && start == end && text?.toString() == "\n"

class Editing(private val folder: Folder) {
    var draft by mutableStateOf<Draft?>(null)
        private set

    fun begin(page: Page, at: Int) {
        if (folder.writable && page.note != null && draft == null) {
            val first = if (page.note.propertyError == null) bodyStart(page.source) else 0
            draft = Draft(page, at.coerceIn(first, page.source.length), folder.provider?.state)
        }
    }

    suspend fun finish(copy: Boolean = false, useOther: Boolean = false) {
        val current = draft ?: return
        if (current.finishing) return
        current.finishing = true
        try {
            val entry = current.page.entry
            val copyPage = if (copy) {
                val path = withContext(Dispatchers.IO) { folder.vault.saveCopy(entry.path, current.source) }
                folder.refresh()
                folder.read(folder.files.getValue(path))
            } else null
            if (!copy && !useOther) {
                if (current.error != null && !current.checkForChanges(folder)) return
                if (!current.flush(folder)) return
            }
            val updated = folder.read(entry)
            folder.ui.tabs.all.filter { it.page?.entry == entry }.forEach { it.reload(updated) }
            if (copyPage != null) folder.ui.tabs.show(copyPage, Visit.Open)
            if (!useOther) folder.ui.tabs.current.readingOffset = current.end
            current.clearLocal()
            draft = null
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            current.error = VaultException.Unavailable()
        } finally {
            current.finishing = false
        }
    }
}
