package build.mycelium.datalith

import android.content.ContentResolver
import android.net.Uri
import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

internal class Preferences {
    var appearance by mutableStateOf(AppearancePreference(ThemePreference.SYSTEM, null))
        private set
    var opening by mutableStateOf(OpeningPreference(OpeningMode.READING, null))
        private set
    private val choices = mutableStateMapOf<Boolean, ThemeChoice>()
    var personal by mutableStateOf(emptyList<PersonalTheme>())
        private set
    var removed by mutableStateOf<Pair<String, DeletedTheme>?>(null)
        private set
    var error by mutableStateOf<String?>(null)
    val warnings get() = choices.values.mapNotNull { it.message }.distinct()
    companion object {
        val builtIns by lazy { builtInThemes() }
    }

    init { reload() }

    fun variant(dark: Boolean) = choices.getValue(dark).variant
    fun dark(systemDark: Boolean) = when (appearance.mode) {
        ThemePreference.SYSTEM -> systemDark
        ThemePreference.DARK -> true
        ThemePreference.LIGHT -> false
    }

    private fun reload() {
        try {
            appearance = appearancePreference()
            opening = openingPreference()
        } catch (_: VaultException) {
            error = text(TextKey.UNAVAILABLE)
        }
        for (dark in listOf(false, true)) {
            choices[dark] = try {
                currentTheme(dark)
            } catch (_: VaultException) {
                val key = if (dark) "darkTheme" else "lightTheme"
                val saved = runCatching { readSettings()[key] }.getOrNull()
                val default = palette(dark)
                ThemeChoice(builtIns.first { it.dark == dark && it.colors == default }, saved,
                    (saved ?: text(TextKey.THEMES)) + " · " + text(TextKey.UNAVAILABLE))
            }
        }
    }

    private fun change(action: () -> Unit) {
        error = null
        try {
            action()
        } catch (e: VaultException) {
            error = text(if (e is VaultException.Conflict) TextKey.CONFLICT else TextKey.UNAVAILABLE)
        }
        reload()
    }

    fun appearance(mode: ThemePreference) = change { chooseAppearance(appearance.saved, mode) }
    fun opening(mode: OpeningMode) = change { chooseOpeningMode(opening.saved, mode) }
    fun select(theme: ThemeVariant) = change { chooseTheme(theme.dark, choices[theme.dark]?.saved, theme.name) }

    fun loadPersonal() {
        personal = try {
            personalThemes()
        } catch (_: VaultException) {
            error = text(TextKey.PERSONAL_THEMES) + " · " + text(TextKey.UNAVAILABLE)
            emptyList()
        }
    }

    suspend fun importFile(resolver: ContentResolver, uri: Uri): PersonalTheme? {
        val theme = try {
            withContext(Dispatchers.IO) {
                val limit = themeImportLimit().toInt()
                val bytes = ByteArray(limit + 1)
                val size = resolver.openInputStream(uri)?.use { stream ->
                    var count = 0
                    while (count <= limit) {
                        val read = stream.read(bytes, count, bytes.size - count)
                        if (read < 0) break
                        count += read
                    }
                    count
                } ?: throw IOException()
                require(size <= limit)
                importTheme(bytes.copyOf(size))
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = text(TextKey.THEME_IMPORT_FAILED)
            return null
        }
        error = theme.ignored.takeIf { it.isNotEmpty() }?.let {
            (listOf(text(TextKey.IGNORED_THEME_VALUES)) + it).joinToString("\n")
        }
        loadPersonal()
        reload()
        return theme
    }

    fun remove(theme: PersonalTheme) {
        change {
            val deletion = deleteTheme(theme.family, theme.revision)
            dismissUndo()
            removed = theme.family to deletion
        }
        loadPersonal()
    }

    fun undo() {
        change {
            removed?.second?.undo()
            dismissUndo()
        }
        loadPersonal()
    }

    fun dismissUndo() {
        removed?.second?.close()
        removed = null
    }
}
