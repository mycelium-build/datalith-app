package build.mycelium.datalith.native.ui.todo

import build.mycelium.datalith.native.data.defaultTodoQuery
import build.mycelium.datalith.native.workspace.afterTaskEdit
import org.junit.Assert.*
import org.junit.Test
import uniffi.datalith_android_ffi.*

class TodoPresentationTest {
    @Test
    fun barDotsReflectOnlyTheControlsInTheirSheet() {
        val defaults = defaultTodoQuery()
        assertFalse(defaults.filtered)
        assertFalse(defaults.sorted)
        assertFalse(defaults.copy(search = "guide", collapsed = listOf(1)).filtered)
        assertTrue(defaults.copy(tags = listOf("+datalith-docs")).filtered)
        assertTrue(defaults.copy(priority = "A").filtered)
        assertTrue(defaults.copy(status = TodoStatus.COMPLETED).filtered)
        assertTrue(defaults.copy(reverse = true).sorted)
        assertTrue(defaults.copy(sort = TodoSort.PROJECT).sorted)
    }

    @Test
    fun addingAChildExpandsItsParentAndKeepsLaterBranchesCollapsed() {
        val query = defaultTodoQuery().copy(collapsed = listOf(0, 3, 5))
        assertEquals(listOf(0, 6), query.afterTaskEdit(3, TodoChange("", 4, null)).collapsed)
    }

    @Test
    fun deletingASubtreeKeepsSurvivingBranchesCollapsed() {
        val query = defaultTodoQuery().copy(collapsed = listOf(0, 3, 4, 6))
        val deletion = TodoDeletion(3, "", "")
        assertEquals(listOf(0, 3), query.afterTaskEdit(3, TodoChange("", null, deletion)).collapsed)
    }
}
