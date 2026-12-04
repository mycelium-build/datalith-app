package build.mycelium.datalith.native.shell

import build.mycelium.datalith.native.data.BaseDocument
import build.mycelium.datalith.native.data.Document
import build.mycelium.datalith.native.shell.LegacyTool.*
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.datalith_android_ffi.*

/**
 * The tools the old Base screens add after the core's content bar (until S6). The bar of notes,
 * images and todo lists (← →, sidebar toggle, Edit/Read, Share, Filter, Sort) is the core's, tested
 * by `bars_match_the_spec_table`.
 */
class ContentActionsTest {
    @Test
    fun legacyToolsFollowTheDocumentAndVaultPermissions() {
        val note = Document("Note.md", "", emptyList())
        for (readOnly in listOf(false, true)) {
            assertEquals(emptyList<LegacyTool>(), null.legacyTools(readOnly))
            assertEquals(emptyList<LegacyTool>(), note.legacyTools(readOnly))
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
