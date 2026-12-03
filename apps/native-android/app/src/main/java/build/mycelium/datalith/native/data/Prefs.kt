package build.mycelium.datalith.native.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.*
import androidx.datastore.preferences.preferencesDataStore
import build.mycelium.datalith.core.LegacyPrefs
import build.mycelium.datalith.core.LegacyRecent
import build.mycelium.datalith.core.LegacyVaultMemory
import kotlinx.coroutines.flow.first
import org.json.JSONArray

private val Context.store by preferencesDataStore("workspace")

data class Recent(val uri: String, val name: String)

/** The documentation's key in this store's per-vault entries. */
const val DOCUMENTATION_KEY = "datalith:documentation"

data class CheckedFiles(val recents: List<String>, val missing: Set<String>)

class Prefs(private val store: DataStore<Preferences>) {
    constructor(context: Context) : this(context.store)

    private val recentKey = stringPreferencesKey("recents")
    private val currentKey = stringPreferencesKey("current")

    private fun decode(raw: String?): List<Recent> {
        val items = JSONArray(raw ?: "[]")
        return (0 until items.length())
            .map { items.getJSONArray(it) }
            .map { Recent(it.getString(0), it.getString(1)) }
    }

    /**
     * What this store kept that the core's prefs.json now owns: recent vaults, the open vault, and
     * each vault's expanded folders and current file. Read once, by the migration; the store
     * itself is left as it is, so an earlier build still runs (architecture §9.3).
     */
    suspend fun legacyPrefs(): LegacyPrefs {
        val data = store.data.first()
        val recents = decode(data[recentKey])
        val current = data[currentKey]
        val vaults =
            (recents.map { it.uri } + listOfNotNull(current) + DOCUMENTATION_KEY).distinct().map {
                LegacyVaultMemory(
                    it.takeUnless { uri -> uri == DOCUMENTATION_KEY },
                    data[stringSetPreferencesKey("expanded/$it")].orEmpty().sorted(),
                    data[stringPreferencesKey("last/$it")],
                )
            }
        return LegacyPrefs(
            recents.map { LegacyRecent(it.uri, it.name) },
            current?.takeUnless { it == DOCUMENTATION_KEY },
            current == DOCUMENTATION_KEY,
            vaults,
        )
    }

    suspend fun last(uri: String) = store.data.first()[stringPreferencesKey("last/$uri")]

    private fun paths(raw: String?): List<String> {
        val array = JSONArray(raw ?: "[]")
        return (0 until array.length()).map(array::getString)
    }

    suspend fun recentFiles(uri: String) =
        paths(store.data.first()[stringPreferencesKey("files/$uri")])

    /**
     * The recent files of search (until S4C), without those [missingFiles] reports gone: they are
     * dropped from the store too. ← → and where each file was left are the core's.
     */
    suspend fun checkedFiles(
        uri: String,
        missingFiles: suspend (List<String>) -> Set<String>,
    ): CheckedFiles {
        val recents = recentFiles(uri)
        val missing = missingFiles((recents + listOfNotNull(last(uri))).distinct())
        if (missing.isEmpty()) return CheckedFiles(recents, missing)
        rewrite(uri) { path -> path.takeUnless(missing::contains) }
        return CheckedFiles(recents - missing, missing)
    }

    /** A file renamed, moved or deleted ([map] gives its new path, or null). */
    suspend fun rewrite(uri: String, map: (String) -> String?) {
        store.edit {
            val files = stringPreferencesKey("files/$uri")
            val last = stringPreferencesKey("last/$uri")
            it[files] = JSONArray(paths(it[files]).mapNotNull(map).distinct()).toString()
            it[last]?.let { path -> map(path)?.let { next -> it[last] = next } ?: it.remove(last) }
        }
    }

    /** A file was shown: it leads the recent files of search. */
    suspend fun opened(uri: String, path: String) {
        store.edit {
            it[stringPreferencesKey("last/$uri")] = path
            val key = stringPreferencesKey("files/$uri")
            it[key] = JSONArray((listOf(path) + paths(it[key])).distinct().take(10)).toString()
        }
    }

    suspend fun clipDestination(): Pair<String, String>? {
        val data = store.data.first()
        return data[stringPreferencesKey("clip-vault")]?.let {
            it to data[stringPreferencesKey("clip-folder")].orEmpty()
        }
    }

    suspend fun rememberClip(vault: String, folder: String) {
        store.edit {
            it[stringPreferencesKey("clip-vault")] = vault
            it[stringPreferencesKey("clip-folder")] = folder
        }
    }
}
