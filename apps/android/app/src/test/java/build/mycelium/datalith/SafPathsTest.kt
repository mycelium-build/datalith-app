package build.mycelium.datalith

import org.junit.Assert.assertEquals
import org.junit.Test

class SafPathsTest {
    @Test fun refreshDropsMissingAndReplacedHandlesBeforeMovingADirectory() {
        val paths = mutableMapOf("Work" to 1, "Work/A" to 2, "Work/B" to 3, "Work/A/Leaf" to 4,
            "Work/Old" to 5, "Work/Old/Leaf" to 6, "Workshop/C" to 7)
        paths.replaceChildren("Work/", mapOf("Work/A" to 2, "Work/Old" to 8, "Work/New" to 9))
        val expected = mapOf("Work" to 1, "Work/A" to 2, "Work/A/Leaf" to 4,
            "Work/Old" to 8, "Workshop/C" to 7, "Work/New" to 9)
        assertEquals(expected, paths)
        paths.relocate("Work", "Atelier", 10) { expected.getValue(it.replaceFirst("Atelier/", "Work/")) }
        assertEquals(4, paths["Atelier/A/Leaf"])
        paths.replaceChildren("", mapOf("Atelier" to 11))
        assertEquals(mapOf("Atelier" to 11), paths)
    }
}
