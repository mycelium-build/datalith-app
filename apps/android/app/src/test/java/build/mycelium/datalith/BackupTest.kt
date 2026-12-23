package build.mycelium.datalith

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.*
import org.junit.Test
import org.w3c.dom.Element

class BackupTest {
    @Test fun noPrivateDataIsTransferable() {
        val parser = DocumentBuilderFactory.newInstance().newDocumentBuilder()
        val app = parser.parse(File("src/main/AndroidManifest.xml"))
            .getElementsByTagName("application").item(0) as Element
        assertEquals("false", app.getAttribute("android:allowBackup"))
        assertEquals("false", app.getAttribute("android:fullBackupContent"))
        val rules = app.getAttribute("android:dataExtractionRules").removePrefix("@xml/")
        val xml = parser.parse(File("src/main/res/xml/$rules.xml"))
        val domains = setOf("root", "file", "database", "sharedpref", "external",
            "device_root", "device_file", "device_database", "device_sharedpref")
        for (transport in listOf("cloud-backup", "device-transfer", "cross-platform-transfer")) {
            val policy = xml.getElementsByTagName(transport).item(0) as Element
            assertEquals(0, policy.getElementsByTagName("include").length)
            val ruleset = policy.getElementsByTagName("exclude")
            val excluded = (0 until ruleset.length).map {
                val rule = ruleset.item(it) as Element
                assertEquals(".", rule.getAttribute("path"))
                rule.getAttribute("domain")
            }
            assertEquals(transport, domains, excluded.toSet())
        }
    }
}
