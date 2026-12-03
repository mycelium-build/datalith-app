package build.mycelium.datalith.native.data

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import java.io.File
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class LinkHistoryTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun backAndForwardAreBoundedBrowsingClearsBothAndRestoringKeepsThem() {
        var history = LinkHistory()
        fun entry(i: Int) = HistoryEntry("notes/$i.md")
        for (i in 0..59) history = history.navigate(Navigation.Link, entry(i))
        assertEquals((10..59).map(::entry), history.back)
        for (i in 60 downTo 11) history = history.navigate(Navigation.Back, entry(i))
        assertEquals((60 downTo 11).map(::entry), history.forward)
        assertTrue(history.back.isEmpty())

        history = history.navigate(Navigation.Forward, entry(10))
        assertEquals(listOf(entry(10)), history.back)
        assertEquals((60 downTo 12).map(::entry), history.forward)
        // Opened from the sidebar or search: a new trail (§11 #1). Reopened at launch: kept (#2).
        assertEquals(LinkHistory(), history.navigate(Navigation.Browse, entry(11)))
        assertEquals(history, history.navigate(Navigation.Restore, entry(11)))
        assertEquals(
            LinkHistory(listOf(entry(10), entry(11))),
            history.navigate(Navigation.Link, entry(11)),
        )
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
    fun relaunchRestoresEachVisitAndVaultAndPrunesMissingPaths() = runBlocking {
        val graph =
            HistoryEntry(
                "folder/é.base",
                "Graph",
                ViewPosition(camera = CameraPosition(-1.25f, 16f, 2.5f, false)),
            )
        val rows =
            graph.copy(
                view = "Table",
                position = ViewPosition(45, mapOf("rows" to ListPosition(8, 55))),
            )
        val board =
            graph.copy(
                view = "Board",
                position =
                    ViewPosition(lists = mapOf("column/\"Done\"" to ListPosition(2, 42)), page = 3),
            )
        val note = HistoryEntry("Notes/N.md", position = ViewPosition(scroll = 1200))
        val lost = HistoryEntry("removed/folder.md")
        val history = LinkHistory(listOf(graph, lost, rows), listOf(lost, note, board))
        val other = LinkHistory(listOf(lost))
        reopen {
            assertEquals(LinkHistory(), history("a"))
            opened("a", HistoryEntry("here.md"), history)
            rememberPosition("a", HistoryEntry("here.md", position = ViewPosition(scroll = 32)))
            opened("b", HistoryEntry("other.md"), other)
        }
        reopen {
            assertEquals("here.md", last("a"))
            assertEquals(32, lastEntry("a")?.position?.scroll)
            assertEquals(history, history("a"))
            assertEquals(other, history("b"))
            val checked =
                checkedFiles("a", null) { paths ->
                    assertEquals(setOf(graph.path, lost.path, note.path, "here.md"), paths.toSet())
                    setOf(lost.path)
                }
            assertEquals(LinkHistory(listOf(graph, rows), listOf(note, board)), checked.history)
            assertEquals(listOf("here.md"), checked.recents)
            rewrite("a") { path -> path.replaceFirst("folder/", "moved/") }
        }
        reopen {
            fun moved(entry: HistoryEntry) = entry.copy(path = "moved/é.base")
            assertEquals(
                LinkHistory(listOf(moved(graph), moved(rows)), listOf(note, moved(board))),
                history("a"),
            )
            assertEquals(other, history("b"))
            assertEquals(listOf("here.md"), recentFiles("a"))
        }
    }
}
