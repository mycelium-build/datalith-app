package build.mycelium.datalith

import org.junit.Assert.assertEquals
import org.junit.Test

class ShareFoldersTest {
    @Test fun inboxesMoveUpWithoutReplacingAnExplicitChoice() {
        val folders = listOf("", "Archive", "Notes", "Scans")
        val ordinary = ShareFolders(folders, emptyList())
        assertEquals(folders, ordinary.choices)
        assertEquals("", ordinary.selected(null, "Missing"))
        assertEquals("Archive", ordinary.selected(null, "Archive"))
        val ready = ShareFolders(folders, listOf("Missing", "Notes", "Scans", "Notes"))
        assertEquals(listOf("Notes", "Scans", "", "Archive"), ready.choices)
        assertEquals("Notes", ready.selected(null, "Archive"))
        assertEquals("Notes", ready.selected(null, ""))
        assertEquals("Scans", ready.selected(null, "Scans"))
        assertEquals("", ready.selected("", "Scans"))
        assertEquals("Archive", ready.selected("Archive", "Scans"))
    }
}
