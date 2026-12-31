package build.mycelium.datalith

import build.mycelium.datalith.core.*
import java.io.File
import java.nio.file.Files
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ShareFoldersTest {
    @get:Rule val vault = TemporaryFolder()
    private val rules get() = vault.root.resolve(".datalith/folders.toml")

    private fun source() = SafInbox(vault.root.path, { parent ->
        requireNotNull(File(parent).listFiles()).map {
            it.path to DocumentInfo(it.name, it.isDirectory, it.length().toULong())
        }
    }, { File(it).readBytes() })

    private fun quickInbox(preferred: String? = null) = source().quickInbox(preferred, { path, folder, data ->
        val target = vault.root.resolve(path).toPath()
        if (folder) Files.createDirectory(target) else Files.write(Files.createFile(target), data)
    }, { path, expected, data ->
        val file = vault.root.resolve(path)
        assertArrayEquals(file.readBytes(), expected)
        file.writeBytes(data)
    })

    @Test fun quickInboxPrefersTheLastDeclaredFolderWithoutRewritingRules() {
        vault.newFolder(".datalith")
        vault.newFolder("Clips")
        vault.newFolder("Later")
        val original = "# Keep this comment\n[[purpose]]\npath='Later'\ninbox=true\n[[purpose]]\npath='Clips'\ninbox=true"
        rules.writeText(original)
        assertEquals("Later", quickInbox("Later"))
        assertEquals("Clips", quickInbox("Other"))
        assertEquals(original, rules.readText())
    }

    @Test fun missingDeclaredInboxRestoresItsParentsWithoutAddingARule() {
        vault.newFolder(".datalith")
        val original = "[[purpose]]\npath='Clips/New'\ninbox=true"
        rules.writeText(original)
        assertEquals("Clips/New", quickInbox())
        assertEquals(listOf("Clips/New"), inboxFolders(source()))
        assertEquals(original, rules.readText())
    }

    @Test fun anExistingRootInboxWinsOverAMissingPreferredFolder() {
        vault.newFolder(".datalith")
        val original = "[[purpose]]\npath='.'\ninbox=true\n[[purpose]]\npath='Later'\ninbox=true"
        rules.writeText(original)
        assertEquals("", quickInbox("Later"))
        assertFalse(vault.root.resolve("Later").exists())
        assertEquals(original, rules.readText())
    }

    @Test fun quickInboxCreatesTheStableRulesAndFolder() {
        assertEquals("Inbox", quickInbox())
        assertTrue(rules.isFile)
        assertTrue(vault.root.resolve("Inbox").isDirectory)
        assertEquals(listOf("Inbox"), inboxFolders(source()))
    }

    @Test fun registeringAnExistingFolderKeepsPurposesAndExclusions() {
        vault.newFolder(".datalith")
        vault.newFolder("Inbox")
        rules.writeText("[[purpose]]\npath='Archive'\ntext='Past'\n[[purpose]]\npath='Inbox'\ntext='Review'\nexclude=true")
        assertEquals("Inbox", quickInbox("Archive"))
        assertEquals(listOf("Inbox"), inboxFolders(source()))
        val updated = rules.readText()
        assertTrue("Archive" in updated && "Past" in updated)
        assertTrue("Review" in updated && "exclude = true" in updated)
    }

    @Test fun malformedRulesAreRejectedBeforeAnyCreation() {
        vault.newFolder(".datalith")
        rules.writeText("[[purpose]")
        assertThrows(InboxException.Invalid::class.java) { quickInbox() }
        assertEquals("[[purpose]", rules.readText())
        assertFalse(vault.root.resolve("Inbox").exists())
    }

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
