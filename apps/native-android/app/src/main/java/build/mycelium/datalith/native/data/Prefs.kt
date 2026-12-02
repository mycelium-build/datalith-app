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
import org.json.JSONObject

private val Context.store by preferencesDataStore("workspace")

data class Recent(val uri: String, val name: String)

/** The documentation's key in this store's per-vault entries. */
const val DOCUMENTATION_KEY = "datalith:documentation"

data class CheckedFiles(
    val recents: List<String>,
    val history: LinkHistory,
    val missing: Set<String>,
)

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

    /** On vault open also check both saved stacks. Search refreshes only need the recent paths. */
    suspend fun checkedFiles(
        uri: String,
        current: LinkHistory?,
        missingFiles: suspend (List<String>) -> Set<String>,
    ): CheckedFiles {
        val recents = recentFiles(uri)
        val history = current ?: history(uri)
        val paths = recents + listOfNotNull(last(uri))
        val toCheck =
            if (current == null) paths + (history.back + history.forward).map { it.path } else paths
        val missing = missingFiles(toCheck.distinct())
        if (missing.isEmpty()) return CheckedFiles(recents, history, missing)
        fun keep(path: String) = path.takeUnless(missing::contains)
        rewrite(uri, ::keep)
        return CheckedFiles(recents - missing, history.mapPaths(::keep), missing)
    }

    private fun historyKey(uri: String) = stringPreferencesKey("history/$uri")

    suspend fun history(uri: String) = LinkHistory.decode(store.data.first()[historyKey(uri)])

    private fun positionKey(uri: String) = stringPreferencesKey("position/$uri")

    suspend fun lastEntry(uri: String) =
        store.data.first()[positionKey(uri)]?.let { HistoryEntry.fromJson(JSONObject(it)) }

    suspend fun rememberPosition(uri: String, entry: HistoryEntry) {
        store.edit { it[positionKey(uri)] = entry.json().toString() }
    }

    suspend fun rewrite(uri: String, map: (String) -> String?) {
        store.edit {
            val position = positionKey(uri)
            it[position]?.let { raw ->
                val entry = HistoryEntry.fromJson(JSONObject(raw))
                val path = map(entry.path)
                if (path == null) it.remove(position)
                else it[position] = entry.copy(path = path).json().toString()
            }
            val files = stringPreferencesKey("files/$uri")
            val last = stringPreferencesKey("last/$uri")
            val history = historyKey(uri)
            it[history]?.let { raw -> it[history] = LinkHistory.decode(raw).mapPaths(map).encode() }
            it[files] = JSONArray(paths(it[files]).mapNotNull(map).distinct()).toString()
            it[last]?.let { path -> map(path)?.let { next -> it[last] = next } ?: it.remove(last) }
        }
    }

    suspend fun opened(uri: String, entry: HistoryEntry, history: LinkHistory) {
        store.edit {
            val path = entry.path
            it[positionKey(uri)] = entry.json().toString()
            it[historyKey(uri)] = history.encode()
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

    suspend fun showHint(): Boolean {
        val key = intPreferencesKey("hint-count")
        var show = false
        store.edit {
            val count = it[key] ?: 0
            show = count < 3
            if (show) it[key] = count + 1
        }
        return show
    }
}
