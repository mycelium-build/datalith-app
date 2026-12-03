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
     * each vault's expanded folders, current file and search's recent files. Read once, by the
     * migration; the store itself is left as it is, so an earlier build still runs (§9.3).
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
                    paths(data[stringPreferencesKey("files/$it")]),
                )
            }
        return LegacyPrefs(
            recents.map { LegacyRecent(it.uri, it.name) },
            current?.takeUnless { it == DOCUMENTATION_KEY },
            current == DOCUMENTATION_KEY,
            vaults,
        )
    }

    private fun paths(raw: String?): List<String> {
        val array = JSONArray(raw ?: "[]")
        return (0 until array.length()).map(array::getString)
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
