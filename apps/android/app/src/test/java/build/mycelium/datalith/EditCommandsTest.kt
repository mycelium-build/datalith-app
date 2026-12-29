package build.mycelium.datalith

import org.junit.Assert.*
import org.junit.Test

class EditCommandsTest {
    @Test fun penStartsAfterTheByteOrderMark() {
        assertEquals(1, bodyStart("\uFEFFGarden"))
    }

    @Test fun penStartsAfterTheProperties() {
        val header = "---\r\ntitle: Garden\r\n---\r\n"
        assertEquals(header.length, bodyStart(header + "Garden"))
        assertEquals(0, bodyStart("Garden\n---\n"))
    }

    @Test fun onlyAnExplicitNewlineContinuesAList() {
        assertTrue(listEnter("\n", 5, 5))
        assertFalse(listEnter(null, 5, 5))
        assertFalse(listEnter("- seed\n", 5, 5))
    }
}
