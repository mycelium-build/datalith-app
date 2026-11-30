package build.mycelium.datalith.native.ui.settings

import java.io.File
import org.junit.Assert.*
import org.junit.Test

class NoticesTest {
    @Test
    fun bundledNoticesHaveUniqueRowsAndReadableLicenseSources() {
        val assets = File("build/generated/noticeAssets")
        val notices = parseNotices(File(assets, "THIRD-PARTY-NOTICES.md").readText())
        assertEquals(notices.size, notices.distinctBy { it.name }.size)
        for (n in notices) {
            assertTrue(n.name, n.sections.isNotEmpty())
            n.file?.let { assertTrue(it, File(assets, it).length() > 0) }
        }
        assertTrue(notices.single { it.name == "Pixeloid Sans" }.file!!.endsWith("LICENSE.txt"))
        val shared = notices.single { it.name == "gpui-kit-assets" }
        assertNotNull(shared.file)
        assertTrue(shared.sections.any { it.contains("Apache License") })
        assertTrue(
            notices
                .single { it.name == "serde" }
                .sections
                .any {
                    it.contains("Permission is hereby granted") ||
                        it.contains("TERMS AND CONDITIONS")
                }
        )
    }
}
