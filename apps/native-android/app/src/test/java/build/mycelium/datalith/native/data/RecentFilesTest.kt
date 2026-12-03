package build.mycelium.datalith.native.data

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import build.mycelium.datalith.native.workspace.CameraPosition
import build.mycelium.datalith.native.workspace.ListPosition
import build.mycelium.datalith.native.workspace.Place
import java.io.File
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * What this shell still keeps itself: the recent files of search (until S4C), and where a visit
 * was left, in its own encoding the core keeps opaque. ← → and their limits, renames and relaunch
 * are the core's (`history_rules`).
 */
class RecentFilesTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun placesRoundTripAndAnythingElseIsTheTop() {
        val places =
            listOf(
                Place(camera = CameraPosition(-1.25f, 16f, 2.5f, false), view = "Graph"),
                Place(45, mapOf("rows" to ListPosition(8, 55)), view = "Table"),
                Place(lists = mapOf("column/\"Done\"" to ListPosition(2, 42)), page = 3, view = "Board"),
                Place(scroll = 1200),
                Place(view = "é view"),
            )
        for (place in places) assertEquals(place, Place.decode(place.encode()))
        for (other in listOf(null, "", "not json", "[1,2]", "{\"lists\": 3}"))
            assertEquals(Place(), Place.decode(other))
    }

    private suspend fun reopen(run: suspend Prefs.() -> Unit) {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        try {
            val store =
                PreferenceDataStoreFactory.create(scope = scope) {
                    File(folder.root, "workspace.preferences_pb")
                }
            Prefs(store).run()
        } finally {
            scope.coroutineContext.job.cancelAndJoin()
        }
    }

    @Test
    fun recentFilesArePerVaultBoundedAndFollowRenamesAndDeletes() = runBlocking {
        reopen {
            for (i in 0..11) opened("a", "notes/$i.md")
            opened("a", "notes/3.md")
            opened("a", "folder/é.base")
            opened("b", "other.md")
        }
        reopen {
            assertEquals("folder/é.base", last("a"))
            assertEquals(
                listOf("folder/é.base", "notes/3.md") + (11 downTo 4).filter { it != 3 }.map { "notes/$it.md" },
                recentFiles("a"),
            )
            assertEquals(listOf("other.md"), recentFiles("b"))
            val checked =
                checkedFiles("a") { paths ->
                    assertEquals(recentFiles("a").toSet(), paths.toSet())
                    setOf("notes/11.md")
                }
            assertEquals(setOf("notes/11.md"), checked.missing)
            assertFalse("notes/11.md" in checked.recents)
            rewrite("a") { path -> path.replaceFirst("folder/", "moved/") }
        }
        reopen {
            assertEquals("moved/é.base", last("a"))
            assertEquals("moved/é.base", recentFiles("a").first())
            assertFalse("notes/11.md" in recentFiles("a"))
            rewrite("a") { path -> path.takeUnless { it == "moved/é.base" } }
            assertNull(last("a"))
            assertEquals(listOf("other.md"), recentFiles("b"))
        }
    }
}
