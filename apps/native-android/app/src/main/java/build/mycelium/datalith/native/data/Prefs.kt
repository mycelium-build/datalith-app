package build.mycelium.datalith.native.data

import android.content.Context
import androidx.datastore.preferences.core.*
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.first
import org.json.JSONArray

private val Context.store by preferencesDataStore("workspace")

data class Recent(val uri: String, val name: String)

class Prefs(private val context: Context) {
    private val recentKey = stringPreferencesKey("recents")
    private val currentKey = stringPreferencesKey("current")

    private fun decode(raw: String?): List<Recent> {
        val items = JSONArray(raw ?: "[]")
        return (0 until items.length())
            .map { items.getJSONArray(it) }
            .map { Recent(it.getString(0), it.getString(1)) }
    }

    suspend fun recents() = decode(context.store.data.first()[recentKey])

    suspend fun current() = context.store.data.first()[currentKey]

    suspend fun select(recent: Recent) {
        context.store.edit {
            it[currentKey] = recent.uri
            if (recent == VaultRepository.documentation) return@edit
            it[recentKey] =
                encode(listOf(recent) + decode(it[recentKey]).filter { r -> r.uri != recent.uri })
        }
    }

    suspend fun remove(uri: String) {
        context.store.edit {
            if (it[currentKey] == uri) it.remove(currentKey)
            it[recentKey] = encode(decode(it[recentKey]).filter { r -> r.uri != uri })
        }
    }

    private fun encode(items: List<Recent>) =
        JSONArray().apply { items.forEach { put(JSONArray().put(it.uri).put(it.name)) } }.toString()

    suspend fun expanded(uri: String) =
        context.store.data.first()[stringSetPreferencesKey("expanded/$uri")].orEmpty()

    suspend fun expand(uri: String, paths: Set<String>) {
        context.store.edit { it[stringSetPreferencesKey("expanded/$uri")] = paths }
    }

    suspend fun last(uri: String) = context.store.data.first()[stringPreferencesKey("last/$uri")]

    private fun paths(raw: String?): List<String> {
        val array = JSONArray(raw ?: "[]")
        return (0 until array.length()).map(array::getString)
    }

    suspend fun recentFiles(uri: String) =
        paths(context.store.data.first()[stringPreferencesKey("files/$uri")])

    suspend fun rewrite(uri: String, from: String, to: String?) {
        fun map(path: String) =
            if (path == from || path.startsWith("$from/")) to?.plus(path.removePrefix(from))
            else path
        context.store.edit {
            val files = stringPreferencesKey("files/$uri")
            val last = stringPreferencesKey("last/$uri")
            val expanded = stringSetPreferencesKey("expanded/$uri")
            it[files] = JSONArray(paths(it[files]).mapNotNull(::map).distinct()).toString()
            it[expanded] = it[expanded].orEmpty().mapNotNull(::map).toSet()
            it[last]?.let { path -> map(path)?.let { next -> it[last] = next } ?: it.remove(last) }
        }
    }

    suspend fun opened(uri: String, path: String) {
        context.store.edit {
            it[stringPreferencesKey("last/$uri")] = path
            val key = stringPreferencesKey("files/$uri")
            it[key] = JSONArray((listOf(path) + paths(it[key])).distinct().take(10)).toString()
        }
    }

    suspend fun clipDestination(): Pair<String, String>? {
        val data = context.store.data.first()
        return data[stringPreferencesKey("clip-vault")]?.let {
            it to data[stringPreferencesKey("clip-folder")].orEmpty()
        }
    }

    suspend fun rememberClip(vault: String, folder: String) {
        context.store.edit {
            it[stringPreferencesKey("clip-vault")] = vault
            it[stringPreferencesKey("clip-folder")] = folder
        }
    }

    suspend fun showHint(): Boolean {
        val key = intPreferencesKey("hint-count")
        var show = false
        context.store.edit {
            val count = it[key] ?: 0
            show = count < 3
            if (show) it[key] = count + 1
        }
        return show
    }
}
