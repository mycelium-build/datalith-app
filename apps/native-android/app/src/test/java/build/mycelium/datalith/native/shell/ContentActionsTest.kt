package build.mycelium.datalith.native.shell

import build.mycelium.datalith.native.data.BaseDocument
import build.mycelium.datalith.native.data.Document
import build.mycelium.datalith.native.shell.LegacyTool.*
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.datalith_android_ffi.*

/**
 * The tools the old todo and Base screens add after the core's content bar (until S5 and S6). The
 * bar of notes and images (← →, sidebar toggle, Edit/Read, Share) is the core's, tested by
 * `bars_match_the_spec_table`.
 */
class ContentActionsTest {
    @Test
    fun legacyToolsFollowTheDocumentAndVaultPermissions() {
        val note = Document("Note.md", "", emptyList())
        val todo =
            note.copy(path = "todo.txt", todo = TodoPage(emptyList(), emptyList(), emptyList(), 0))
        for (readOnly in listOf(false, true)) {
            assertEquals(emptyList<LegacyTool>(), null.legacyTools(readOnly))
            assertEquals(emptyList<LegacyTool>(), note.legacyTools(readOnly))
            assertEquals(listOf(Filter, Sort), todo.legacyTools(readOnly))
            for (layout in BaseLayout.entries) {
                val base = BaseDocument(selected = BaseViewInfo("View", layout))
                val expected =
                    when {
                        layout == BaseLayout.GRAPH -> listOf(Fit, Find)
                        readOnly -> emptyList()
                        layout == BaseLayout.KANBAN -> listOf(NewCard, EditDefinition)
                        else -> listOf(EditDefinition)
                    }
                assertEquals(expected, note.copy(base = base).legacyTools(readOnly))
                // A Base whose definition fails keeps its tools but Edit definition.
                if (!readOnly && layout != BaseLayout.GRAPH)
                    assertEquals(
                        expected - EditDefinition,
                        note.copy(base = base.copy(error = "bad")).legacyTools(readOnly),
                    )
            }
        }
    }
}
