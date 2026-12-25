package build.mycelium.datalith

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.*
import org.junit.Test
import org.w3c.dom.Element

class BackupTest {
    @Test fun onlyRecoveryIsTransferable() {
        val parser = DocumentBuilderFactory.newInstance().newDocumentBuilder()
        val app = parser.parse(File("src/main/AndroidManifest.xml"))
            .getElementsByTagName("application").item(0) as Element
        assertEquals("true", app.getAttribute("android:allowBackup"))
        assertFalse(app.hasAttribute("android:backupAgent"))
        fun rules(key: String) = parser.parse(File("src/main/res/xml/" +
            app.getAttribute(key).removePrefix("@xml/") + ".xml")).documentElement
        fun verify(policy: Element) {
            val children = policy.getElementsByTagName("*")
            assertEquals(1, children.length)
            val rule = children.item(0) as Element
            assertEquals("include", rule.tagName)
            assertEquals(2, rule.attributes.length)
            assertEquals("file", rule.getAttribute("domain"))
            assertEquals("mobile-recovery", rule.getAttribute("path"))
        }
        verify(rules("android:fullBackupContent"))
        val xml = rules("android:dataExtractionRules")
        assertEquals(6, xml.getElementsByTagName("*").length)
        for (transport in listOf("cloud-backup", "device-transfer", "cross-platform-transfer")) {
            val policies = xml.getElementsByTagName(transport)
            assertEquals(1, policies.length)
            verify(policies.item(0) as Element)
        }
    }
}
