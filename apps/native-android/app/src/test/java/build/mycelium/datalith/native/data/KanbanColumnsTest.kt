package build.mycelium.datalith.native.data

import org.junit.Assert.*
import org.junit.Test
import uniffi.datalith_android_ffi.BaseGroup

class KanbanColumnsTest {
    private fun group(name: String) = BaseGroup(name, 1uL, name, emptyList(), emptyList())

    @Test
    fun emptiedColumnsKeepTheirPositionAndUseFreshCountsWhenRefilled() {
        val old = listOf("A", "B", "C", "D").map(::group)
        val fresh = listOf("B", "C", "E").map(::group)
        val retained = retainEmptyColumns(fresh, old)
        assertEquals(listOf("A", "B", "C", "D", "E"), retained.map { it.heading })
        assertEquals(listOf(0uL, 1uL, 1uL, 0uL, 1uL), retained.map { it.count })
        val refilled = retainEmptyColumns(old, retained)
        assertEquals(1uL, refilled.first { it.heading == "A" }.count)
        assertEquals(0uL, refilled.first { it.heading == "E" }.count)
        assertEquals(old, retainEmptyColumns(old, emptyList()))
    }
}
