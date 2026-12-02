package build.mycelium.datalith.native.shell

import build.mycelium.datalith.native.data.BaseDocument
import build.mycelium.datalith.native.data.Document
import build.mycelium.datalith.native.shell.ContentAction.*
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.datalith_android_ffi.*

class ContentActionsTest {
    @Test
    fun contentActionsFollowTheDocumentAndVaultPermissions() {
        val note = Document("Note.md", "", emptyList())
        val todo =
            note.copy(path = "todo.txt", todo = TodoPage(emptyList(), emptyList(), emptyList(), 0))
        for (readOnly in listOf(false, true)) {
            assertEquals(emptyList<ContentAction>(), null.contentActions(readOnly))
            assertEquals(
                if (readOnly) listOf(Share) else listOf(ToggleEditing, Share),
                note.contentActions(readOnly),
            )
            assertEquals(listOf(Share), note.copy(path = "Image.png").contentActions(readOnly))
            assertEquals(listOf(Filter, Sort), todo.contentActions(readOnly))
            for (layout in BaseLayout.entries) {
                val base = BaseDocument(selected = BaseViewInfo("View", layout))
                val expected =
                    when {
                        layout == BaseLayout.GRAPH -> listOf(Fit, Find)
                        readOnly -> emptyList()
                        layout == BaseLayout.KANBAN -> listOf(NewCard, EditDefinition)
                        else -> listOf(EditDefinition)
                    }
                assertEquals(expected, note.copy(base = base).contentActions(readOnly))
            }
        }
    }
}
