package build.mycelium.datalith

import build.mycelium.datalith.core.Entry
import org.junit.Assert.*
import org.junit.Test

class NoteTabsTest {
    private fun page(title: String) = Page(Entry("$title.md", "", title, "note", false, true))

    @Test fun tabsKeepTheirOwnHistoryAndPosition() {
        val tabs = NoteTabs()
        val first = tabs.current
        val a = page("A")
        val b = page("B")
        tabs.show(a, Visit.Open)
        first.scroll.requestScrollToItem(4, 17)
        tabs.show(b, Visit.Open)
        tabs.show(a, Visit.NewTab)
        assertNull(tabs.current.back)
        tabs.close(tabs.current)
        assertSame(first, tabs.current)
        assertEquals(a.entry, first.back)
        tabs.show(a, Visit.Back)
        assertEquals(4, first.scroll.firstVisibleItemIndex)
        assertEquals(17, first.scroll.firstVisibleItemScrollOffset)
        assertEquals(b.entry, first.forward)
        tabs.show(page("C"), Visit.Open)
        assertNull(first.forward)
    }
}
