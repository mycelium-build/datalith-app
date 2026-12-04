package build.mycelium.datalith.native.data

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.core.stringSetPreferencesKey
import build.mycelium.datalith.core.LegacyPrefs
import build.mycelium.datalith.core.LegacyRecent
import build.mycelium.datalith.core.LegacyVaultMemory
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** What the earlier builds' DataStore hands to the core's prefs.json, once (S1A). */
class PrefsMigrationTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun theOldStoreBecomesTheCoresRecentsOpenVaultAndPerVaultMemory() = runBlocking {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        try {
            val store =
                PreferenceDataStoreFactory.create(scope = scope) {
                    File(folder.root, "workspace.preferences_pb")
                }
            store.edit {
                it[stringPreferencesKey("recents")] =
                    """[["content://b","Beta"],["content://a","Alpha"]]"""
                it[stringPreferencesKey("current")] = "content://a"
                it[stringSetPreferencesKey("expanded/content://a")] = setOf("x/y", "x")
                it[stringPreferencesKey("last/content://a")] = "x/y/Note.md"
                it[stringPreferencesKey("last/$DOCUMENTATION_KEY")] = "Welcome.md"
            }
            assertEquals(
                LegacyPrefs(
                    listOf(LegacyRecent("content://b", "Beta"), LegacyRecent("content://a", "Alpha")),
                    "content://a",
                    false,
                    listOf(
                        LegacyVaultMemory("content://b", emptyList(), null, emptyList()),
                        LegacyVaultMemory("content://a", listOf("x", "x/y"), "x/y/Note.md", emptyList()),
                        LegacyVaultMemory(null, emptyList(), "Welcome.md", emptyList()),
                    ),
                ),
                Prefs { store.data.first() }.legacyPrefs(),
            )
            // Search's recent files are handed over too, the whole ordered list per vault.
            store.edit {
                it[stringPreferencesKey("files/content://a")] = """["x/y/Note.md","b.md","c/d.md"]"""
            }
            assertEquals(
                listOf("x/y/Note.md", "b.md", "c/d.md"),
                Prefs { store.data.first() }.legacyPrefs().vaults.single { it.grant == "content://a" }.recentFiles,
            )
            store.edit { it[stringPreferencesKey("current")] = DOCUMENTATION_KEY }
            val documentation = Prefs { store.data.first() }.legacyPrefs()
            assertEquals(null to true, documentation.openGrant to documentation.openDocumentation)
        } finally {
            scope.coroutineContext.job.cancelAndJoin()
        }
    }
}
