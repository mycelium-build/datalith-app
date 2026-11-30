package build.mycelium.datalith.native.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.*
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.*
import uniffi.datalith_android_ffi.*

private val Context.settingsStore by preferencesDataStore("settings")

enum class DisplayMode {
    System,
    Light,
    Dark,
}

enum class FontRole {
    Interface,
    Reading,
    Headings,
    Code,
}

enum class Family(val label: String) {
    Default("Default"),
    Sans("System sans"),
    Serif("System serif"),
    Mono("System monospace"),
    Pixel("Pixeloid Sans");

    fun effective(role: FontRole): Family =
        if (this != Default) this
        else
            when (role) {
                FontRole.Headings -> Pixel
                FontRole.Code -> Mono
                else -> Sans
            }

    companion object {
        fun imported(value: String?) =
            when (value?.lowercase()) {
                "system sans",
                "sans-serif" -> Sans
                "system serif",
                "serif" -> Serif
                "system monospace",
                "monospace" -> Mono
                "pixeloid sans" -> Pixel
                else -> Default
            }
    }
}

private fun fontKey(variant: String, role: FontRole) =
    stringPreferencesKey("font/${role.name}/$variant")

private fun slotKey(dark: Boolean) = stringPreferencesKey(if (dark) "dark" else "light")

private val displayKey = stringPreferencesKey("display")
private val editingKey = booleanPreferencesKey("open-in-editor")

data class Appearance(
    val builtIn: List<ThemeFamily>,
    val custom: List<ThemeFamily>,
    private val prefs: Preferences,
) {
    val families = builtIn + custom
    val variants = families.flatMap { it.variants }
    val mode =
        DisplayMode.entries.firstOrNull { it.name == prefs[displayKey] } ?: DisplayMode.System
    val editing = prefs[editingKey] ?: false

    fun slot(dark: Boolean) =
        variants.find { it.dark == dark && it.name == prefs[slotKey(dark)] }
            ?: builtIn.first().variants.first { it.dark == dark }

    fun font(v: ThemeVariant, role: FontRole) =
        Family.entries.firstOrNull { it.name == prefs[fontKey(v.name, role)] }
            ?: Family.imported(v.fonts[role.name.lowercase()])
}

class AppearanceStore(
    private val store: DataStore<Preferences>,
    catalog: () -> List<ThemeFamily> = ::builtInThemes,
) {
    constructor(context: Context) : this(context.settingsStore)

    private val builtIn by lazy(catalog)
    private val cache = mutableMapOf<String, ThemeFamily>()

    @Synchronized
    private fun snapshot(prefs: Preferences): Appearance {
        val sources =
            prefs
                .asMap()
                .filterKeys { it.name.startsWith("import/") }
                .values
                .filterIsInstance<String>()
        cache.keys.retainAll(sources.toSet())
        val custom =
            sources
                .map { cache.getOrPut(it) { importTheme(it, emptyList(), emptyList()) } }
                .sortedBy { it.name.lowercase() }
        return Appearance(builtIn, custom, prefs)
    }

    val appearance = store.data.map(::snapshot).flowOn(Dispatchers.IO)

    suspend fun openInEditor() = store.data.first()[editingKey] ?: false

    suspend fun editing(value: Boolean) {
        store.edit { it[editingKey] = value }
    }

    suspend fun mode(value: DisplayMode) {
        store.edit { it[displayKey] = value.name }
    }

    suspend fun apply(v: ThemeVariant) {
        store.edit { it[slotKey(v.dark)] = v.name }
    }

    suspend fun import(source: String) {
        store.edit {
            val current = snapshot(it)
            val added =
                importTheme(
                    source,
                    current.families.map { f -> f.name },
                    current.variants.map { v -> v.name },
                )
            it[stringPreferencesKey("import/${added.name}")] = added.source
        }
    }

    suspend fun remove(family: ThemeFamily) {
        store.edit {
            val key = stringPreferencesKey("import/${family.name}")
            if (key !in it) return@edit
            it.remove(key)
            for (v in family.variants) {
                if (it[slotKey(v.dark)] == v.name) it.remove(slotKey(v.dark))
                FontRole.entries.forEach { role -> it.remove(fontKey(v.name, role)) }
            }
        }
    }

    suspend fun font(v: ThemeVariant, role: FontRole, family: Family) {
        store.edit { it[fontKey(v.name, role)] = family.name }
    }

    suspend fun applyFontsToAll(v: ThemeVariant) {
        store.edit {
            val current = snapshot(it)
            for (target in current.variants) {
                for (role in FontRole.entries) {
                    it[fontKey(target.name, role)] = current.font(v, role).name
                }
            }
        }
    }
}
