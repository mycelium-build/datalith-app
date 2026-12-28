package build.mycelium.datalith

import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Only a confirmed save advances the expected bytes, even if typing continued during I/O. */
class Draft(val page: Page, cursor: Int) {
    var source by mutableStateOf(page.source)
        private set
    var start by mutableIntStateOf(cursor)
    var end by mutableIntStateOf(cursor)
    var error by mutableStateOf<VaultException?>(null)
    var finishing by mutableStateOf(false)
    private var expected = page.source
    private val lock = Mutex()

    fun change(value: String) { source = value }

    suspend fun save(write: suspend (String, String) -> Unit) = lock.withLock {
        val next = source
        if (next != expected) {
            withContext(NonCancellable) {
                write(expected, next)
                expected = next
            }
        }
    }

    suspend fun checkForChanges(folder: Folder): Boolean = lock.withLock {
        try {
            val current = withContext(Dispatchers.IO) { folder.vault.readText(page.entry.path) }
            if (current != expected) throw VaultException.Conflict()
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = e as? VaultException ?: VaultException.Unavailable()
            false
        }
    }

    suspend fun flush(folder: Folder): Boolean {
        return try {
            save { previous, next ->
                withContext(Dispatchers.IO) {
                    folder.vault.save(page.entry.path, previous, next)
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

fun bodyStart(source: String): Int = frontMatter.find(source)?.range?.last?.plus(1) ?: 0

fun listEnter(text: CharSequence?, start: Int, end: Int, yaml: Boolean): Boolean =
    !yaml && start >= 0 && start == end && text?.toString() == "\n"

class Editing(private val folder: Folder) {
    var draft by mutableStateOf<Draft?>(null)
        private set

    fun begin(page: Page, at: Int) {
        if (folder.writable && page.note != null && draft == null) {
            val first = if (page.note.propertyError == null) bodyStart(page.source) else 0
            draft = Draft(page, at.coerceIn(first, page.source.length))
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
