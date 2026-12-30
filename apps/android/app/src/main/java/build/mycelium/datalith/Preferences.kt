package build.mycelium.datalith

import androidx.compose.runtime.*
import build.mycelium.datalith.core.*

val LocalPreferences = staticCompositionLocalOf<Preferences> { error("Missing preferences") }
val LocalStyles = staticCompositionLocalOf<AppStyles> { error("Missing fonts") }
val styles @Composable get() = LocalStyles.current

enum class FontRole(val title: String, val choices: List<String>) {
    Interface("Interface", FontCatalog.interfaceFonts),
    Reading("Reading", FontCatalog.interfaceFonts + FontCatalog.serifs),
    Code("Code", FontCatalog.codeFonts),
    Serif("Serif font", FontCatalog.serifs),
}

internal fun SearchLimits.selection(saved: String?) =
    saved?.toIntOrNull()?.takeIf { it in choices } ?: defaultLimit

class Preferences {
    private var values by mutableStateOf(runCatching { readSettings() }.getOrDefault(emptyMap()))
    var error by mutableStateOf<String?>(null)
    var opening by mutableStateOf(runCatching { openingPreference() }.getOrDefault(OpeningPreference(OpeningMode.READING, null)))
    var appearance by mutableStateOf(runCatching { appearancePreference() }.getOrDefault(AppearancePreference(ThemePreference.SYSTEM, null)))
    var light by mutableStateOf(loadTheme(false))
    var dark by mutableStateOf(loadTheme(true))
    val limits = searchLimits()
    val searchLimit get() = limits.selection(values["searchLimit"])
    val doneLast get() = values["doneLast"].toBoolean()
    val serifTitle get() = values["serifTitle"].toBoolean()
    val serifHeadings get() = values["serifHeadings"].toBoolean()
    val typography by derivedStateOf { AppStyles(this) }

    fun font(role: FontRole) = values["font" + role.name]?.takeIf { it in role.choices } ?: role.choices.first()

    fun set(key: String, value: String) = save {
        setSetting(key, values[key], value)
        values = values + (key to value)
    }

    fun mode(next: OpeningMode) = save {
        chooseOpeningMode(opening.saved, next)
        opening = openingPreference()
    }

    fun appearance(next: ThemePreference) = save {
        chooseAppearance(appearance.saved, next)
        appearance = appearancePreference()
    }

    fun variant(night: Boolean) = if (night) dark else light

    fun select(next: ThemeVariant) = save {
        chooseTheme(next.dark, variant(next.dark).saved, next.name)
        reload()
    }

    fun reload() {
        light = loadTheme(false)
        dark = loadTheme(true)
    }

    private fun loadTheme(night: Boolean) = runCatching { currentTheme(night) }.getOrElse {
        ThemeChoice(builtInThemes().first { it.family == "Datalith" && it.dark == night }, null, null)
    }

    private fun save(change: () -> Unit) {
        try {
            change()
        } catch (_: Exception) {
            error = "This setting couldn’t be saved."
        }
    }
}

class AppStyles(prefs: Preferences) {
    val uiFont = FontCatalog.families.getValue(prefs.font(FontRole.Interface))
    private val serif = FontCatalog.families.getValue(prefs.font(FontRole.Serif))
    private val heading = if (prefs.serifHeadings) serif else Styles.h1.fontFamily
    val codeResource = FontCatalog.regular.getValue(prefs.font(FontRole.Code))
    val body = Styles.body.copy(fontFamily = FontCatalog.families.getValue(prefs.font(FontRole.Reading)))
    val code = Styles.code.copy(fontFamily = FontCatalog.families.getValue(prefs.font(FontRole.Code)))
    val noteTitle = if (prefs.serifTitle) Styles.noteTitle.copy(fontFamily = serif) else Styles.noteTitle
    val h1 = Styles.h1.copy(fontFamily = heading)
    val h2 = Styles.h2.copy(fontFamily = heading)
    val h3 = Styles.h3.copy(fontFamily = heading)
    val brandHero = Styles.brandHero
    val uiSection = Styles.uiSection.copy(fontFamily = uiFont)
    val ui = Styles.ui.copy(fontFamily = uiFont)
    val uiStrong = Styles.uiStrong.copy(fontFamily = uiFont)
    val uiSecondary = Styles.uiSecondary.copy(fontFamily = uiFont)
    val caption = Styles.caption.copy(fontFamily = uiFont)
}

fun Folder.openPreferred(page: Page, mode: OpeningMode) {
    if (documentMode(mode, page.entry.path, !writable, false) == OpeningMode.EDITING)
        ui.editing.begin(page, bodyStart(page.source))
}
