package build.mycelium.datalith

import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.compose.material3.Surface
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.io.File
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test

class PreferencesTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Before fun startCore() { start(compose.activity.filesDir.path) }

    @Test fun galleryTabsAreIndependentOfAppearanceAndSelectionsSurviveReload() {
        val preferences = Preferences()
        val fonts = Fonts(compose.activity)
        val before = preferences.appearance.mode
        val previous = listOf(preferences.variant(false), preferences.variant(true))
        val themes = Preferences.builtIns
        assertEquals(30, themes.size)
        themes.forEach {
            assertTrue(rgba(it.readable().selection).alpha < .26f)
            assertEquals(it.readableLink, it.readable().textLink)
            assertEquals(it.readableOnAccent, it.readable().textOnAccent)
        }
        try {
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    AppTheme(preferences) { Surface { Settings(preferences) {} } }
                }
            }
            fun click(key: TextKey) = compose.onNodeWithText(text(key)).performClick()
            for ((key, mode) in listOf(TextKey.DARK to ThemePreference.DARK, TextKey.SYSTEM to ThemePreference.SYSTEM,
                TextKey.LIGHT to ThemePreference.LIGHT)) {
                click(key)
                compose.waitForIdle()
                val reloaded = Preferences()
                assertEquals(mode, reloaded.appearance.mode)
                assertEquals(mode == ThemePreference.DARK, reloaded.dark(false))
                assertEquals(mode != ThemePreference.LIGHT, reloaded.dark(true))
            }
            click(TextKey.THEMES)
            fun select(name: String) {
                compose.onNode(hasScrollToIndexAction()).performScrollToNode(hasText(name))
                compose.onNodeWithText(name).performClick().assertIsSelected()
            }
            select("Solarized Light")
            click(TextKey.DARK)
            select("Matrix")
            assertEquals(ThemePreference.LIGHT, Preferences().appearance.mode)
            assertTrue(Preferences().variant(true).square)
            select("Catppuccin Mocha")
            assertFalse(Preferences().variant(true).square)
            assertEquals("Solarized Light", Preferences().variant(false).name)
            assertNull(preferences.error)
        } finally {
            compose.runOnIdle {
                previous.forEach(preferences::select)
                preferences.appearance(before)
            }
        }
    }

    @Test fun badFileRemovalFallbackAndUndo() {
        val preferences = Preferences()
        val previous = preferences.variant(false)
        val file = File.createTempFile("personal", ".json", compose.activity.cacheDir)
        fun load() = runBlocking { preferences.importFile(compose.activity.contentResolver, Uri.fromFile(file)) }
        val name = UUID.randomUUID().toString()
        try {
            file.writeText("{")
            assertNull(load())
            assertEquals(text(TextKey.THEME_IMPORT_FAILED), preferences.error)
            file.writeBytes(ByteArray(themeImportLimit().toInt() + 1) { 32 })
            assertNull(load())
            file.writeText("""{"name":"$name","themes":[{"mode":"light","colors":{"background":"#fdeaff","border":"invalid"}}]}""")
            val family = requireNotNull(load())
            assertTrue(family.ignored.isNotEmpty())
            assertTrue(preferences.error.orEmpty().contains(text(TextKey.IGNORED_THEME_VALUES)))
            preferences.select(family.variants.single())
            assertEquals(0xfdeaffffu, Preferences().variant(false).colors.surface)
            preferences.remove(family)
            assertFalse(preferences.personal.any { it.family == name })
            val missing = Preferences()
            assertEquals("Datalith Light", missing.variant(false).name)
            assertTrue(missing.warnings.any { name in it })
            preferences.undo()
            assertEquals(name, Preferences().variant(false).name)
            assertTrue(preferences.warnings.isEmpty())
            assertNull(preferences.error)
        } finally {
            preferences.select(previous)
            preferences.dismissUndo()
            personalThemes().firstOrNull { it.family == name }?.let { deleteTheme(name, it.revision).close() }
            file.delete()
        }
    }

    @Test fun reopeningANoteUsesTheSavedMode() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        val scope = MainScope()
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val preferences = Preferences()
        val previous = preferences.opening.mode
        folder.create(path, false, "start".toByteArray())
        try {
            for (mode in listOf(OpeningMode.EDITING, OpeningMode.READING)) {
                preferences.opening(mode)
                val vault = Vault(context, scope)
                try {
                    compose.runOnIdle { vault.open(tree) }
                    compose.waitUntil(15_000) { !vault.busy }
                    compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
                    compose.waitUntil(15_000) { !vault.busy && vault.current?.path == path }
                    assertEquals(mode == OpeningMode.EDITING, vault.editing)
                    assertEquals("start", vault.source)
                } finally {
                    compose.runOnIdle { vault.close() }
                }
            }
        } finally {
            preferences.opening(previous)
            scope.cancel()
            folder.delete(path, "start".toByteArray())
        }
    }
}
