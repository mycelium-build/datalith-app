package build.mycelium.datalith

import android.net.Uri
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

// Before direct creation, the title editor always had an empty file on disk.
internal fun legacyTitle(context: android.content.Context, tree: Uri, name: String) {
    DraftFile.migrate(context)
    Folder(context, tree).create("$name.md", false, byteArrayOf())
    DraftFile(context, tree).write(Draft("$name.md", "", name, Input.NAME))
}

/** Supply -e scratchTree <persisted SAF tree URI>, as for [ProviderTest]. */
@RunWith(Parameterized::class)
class VaultTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri())
    }

    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    private fun <T> onMain(action: () -> T): T {
        var result: Result<T>? = null
        instrumentation.runOnMainSync { result = runCatching(action) }
        return result!!.getOrThrow()
    }

    private fun await(what: String, condition: () -> Boolean) {
        val limit = System.currentTimeMillis() + 15_000
        while (!onMain(condition)) {
            assertTrue(what, System.currentTimeMillis() < limit)
            Thread.sleep(5)
        }
    }

    @Test fun queuedTasksKeepTypingThroughSaveAndConflict() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.todotxt"
        val release = java.util.concurrent.CountDownLatch(1)
        val started = java.util.concurrent.CountDownLatch(1)
        val vault = onMain {
            Vault(context, scope) { step ->
                if (step == "prepared") {
                    started.countDown()
                    release.await()
                }
            }
        }
        folder.create(path, false, byteArrayOf())
        try {
            onMain { vault.open(tree) }
            await("ready") { !vault.busy && vault.indexState == IndexState.READY }
            onMain { vault.select(vault.entries.single { it.path == path }) }
            await("selected") { !vault.busy && vault.current?.path == path }
            onMain { vault.beginTask(); vault.changeInput("one"); vault.submitTask {} }
            assertTrue(started.await(15, java.util.concurrent.TimeUnit.SECONDS))
            onMain {
                assertEquals("", vault.draft?.value)
                for (line in listOf("two", "three")) {
                    vault.changeInput(line)
                    vault.submitTask {}
                    assertEquals("", vault.draft?.value)
                }
                vault.changeInput("four")
            }
            val journal = DraftFile(context, tree)
            assertEquals("one\ntwo\nthree\nfour\n", journal.read()?.document())
            release.countDown()
            await("drained") { !vault.busy }
            val saved = "one\ntwo\nthree\n"
            folder.list()
            assertEquals(saved, String(folder.read(path)))
            assertEquals("four", journal.read()?.value)
            folder.write(path, saved.toByteArray(), "outside".toByteArray())
            onMain { vault.submitTask {}; vault.changeInput("five") }
            await("conflict") { vault.conflict && !vault.busy }
            assertEquals(saved + "four\nfive\n", journal.read()?.document())
            assertEquals("outside", String(folder.read(path)))
        } finally {
            release.countDown()
            await("finished") { !vault.busy }
            onMain { if (vault.draft?.path == path) vault.endInput(); vault.close(); scope.cancel() }
            folder.list()
            folder.delete(path, folder.read(path))
        }
    }

    @Test fun leavingPendingCreationKeepsTheDraftAndTheNextEditorIndependent() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val other = "$name-other.md"
        folder.create(other, false, "outside".toByteArray())
        val release = java.util.concurrent.CountDownLatch(1)
        val started = java.util.concurrent.CountDownLatch(1)
        val vault = onMain {
            Vault(context, scope) { step ->
                if (step == "before-create") {
                    started.countDown()
                    check(release.await(30, java.util.concurrent.TimeUnit.SECONDS))
                }
            }
        }
        try {
            onMain { vault.open(tree) }
            await("opened") { !vault.busy }
            onMain { vault.create(TextKey.NEW_NOTE, name, "") }
            await("title") { vault.naming && !vault.busy }
            assertFalse(folder.list().any { it.path == "$name.md" })
            onMain { vault.changeInput("$name-final"); vault.enterTitle(); vault.changeInput("red apple") }
            assertTrue(started.await(10, java.util.concurrent.TimeUnit.SECONDS))
            onMain { vault.finishEditing() }
            await("reading") { !vault.editing && vault.source == "red apple" }
            onMain { vault.flushDrawer { vault.showFiles = true } }
            await("files") { vault.showFiles && !vault.busy }
            onMain { vault.select(vault.entries.single { it.path == other }) }
            await("other") { vault.current?.path == other && !vault.busy }
            onMain { vault.beginEditing(0); vault.changeInput("second") }
            assertEquals("second", DraftFile(context, tree).read()?.value)
            release.countDown()
            await("both saved") { vault.entries.any { it.path == "$name-final.md" } && vault.source == "second" }
            assertEquals(other, vault.current?.path)
            assertTrue(vault.editing)
            onMain { vault.home() }
            await("home") { vault.name.isEmpty() }
            assertEquals(setOf(other, "$name-final.md"), folder.list().map { it.path }.filter { it.startsWith(name) }.toSet())
            assertEquals("red apple", String(folder.read("$name-final.md")))
            assertEquals("second", String(folder.read(other)))
        } finally {
            release.countDown()
            onMain { if (vault.draft?.path?.startsWith(name) == true) vault.endInput(); vault.close(); scope.cancel() }
            folder.list().filter { it.path.startsWith(name) }.forEach { folder.delete(it.path, folder.read(it.path)) }
        }
    }

    @Test fun interruptedTitleAndRefusedNameKeepBothDrafts() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val taken = "$name-taken.md"
        val journal = DraftFile(context, tree, creation = true)
        val vault = onMain { Vault(context, scope) }
        folder.create(taken, false, byteArrayOf())
        try {
            onMain { vault.open(tree) }
            await("open") { !vault.busy }
            onMain { vault.create(TextKey.NEW_NOTE, name, "") }
            await("naming") { vault.naming }
            onMain { vault.changeInput("$name-taken"); vault.close(); vault.open(tree) }
            await("title restored") { vault.naming && !vault.busy }
            assertEquals("$name-taken", vault.editor?.field?.text.toString())
            onMain { vault.enterTitle(); vault.changeInput("red apple"); vault.finishEditing() }
            await("refused") { vault.creationError?.contains(taken) == true && !vault.busy }
            assertEquals("red apple", journal.read()?.body)
            onMain { vault.recoverCreation() }
            await("correct title") { !vault.busy && vault.naming }
            onMain { vault.changeInput("$name-fixed"); vault.enterTitle() }
            await("published") { !vault.creating && vault.source == "red apple" }
            assertEquals("red apple", vault.editor?.field?.text.toString())
            assertNull(journal.read())
            assertEquals(setOf(taken, "$name-fixed.md"), folder.list().map { it.path }.filter { it.startsWith(name) }.toSet())
            assertEquals("", String(folder.read(taken)))
            assertEquals("red apple", String(folder.read("$name-fixed.md")))
        } finally {
            onMain { vault.close(); scope.cancel() }
            if (journal.read()?.path?.startsWith(name) == true) journal.clear()
            folder.list().filter { it.path.startsWith(name) }.forEach { folder.delete(it.path, folder.read(it.path)) }
        }
    }

    @Test fun killedWhileCreating() {
        val args = InstrumentationRegistry.getArguments()
        val path = args.getString("draftPath") ?: return
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val name = path.removeSuffix(".creation.md")
        val typed = "body $name"
        val step = args.getString("killAt")
        val recovery = args.containsKey("recovery")
        val vault = onMain {
            Vault(context, scope) { if (step == it) android.os.Process.killProcess(android.os.Process.myPid()) }
        }
        if (step != null && !recovery) {
            onMain { vault.open(tree) }
            await("opened") { !vault.busy }
            onMain { vault.create(TextKey.NEW_NOTE, name, "") }
            await("naming") { !vault.busy && vault.naming }
            onMain {
                vault.changeInput("$name.creation")
                vault.enterTitle()
                vault.changeInput(typed)
                if (step == "before-title") android.os.Process.killProcess(android.os.Process.myPid())
            }
        } else onMain { vault.resume() }
        await("published") { !vault.busy && !vault.creating }
        if (step != null) fail("Did not reach $step")
        assertEquals(path, vault.current?.path)
        assertNull(vault.error)
        assertFalse(vault.conflict)
        assertEquals(typed, vault.source)
        onMain { vault.home() }
        await("closed") { vault.name.isEmpty() && !vault.busy }
        onMain { scope.cancel() }
        val folder = Folder(context, tree)
        assertEquals(listOf(path), folder.list().map { it.path }.filter { it.startsWith(name) })
        assertEquals(typed, String(folder.read(path)))
        assertNull(DraftFile(context, tree, creation = true).read())
        folder.delete(path, typed.toByteArray())
    }

    @Test fun newBodyIsJournaledWhileRenameBlocksTheWriter() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val release = java.util.concurrent.CountDownLatch(1)
        val started = java.util.concurrent.CountDownLatch(1)
        val vault = onMain {
            Vault(context, scope) { step ->
                if (step == "renamed") {
                    started.countDown()
                    release.await()
                }
            }
        }
        try {
            legacyTitle(context, tree, name)
            onMain { vault.open(tree) }
            await("ready") { !vault.busy && vault.indexState == IndexState.READY }
            await("created") { !vault.busy && vault.naming }
            onMain { vault.changeInput("$name-new"); vault.enterTitle() }
            assertTrue(started.await(15, java.util.concurrent.TimeUnit.SECONDS))
            val editor = onMain {
                assertTrue(vault.editing)
                vault.changeInput("first")
                vault.background()
                vault.changeInput("first letter")
                vault.editor
            }
            val journal = DraftFile(context, tree).read()!!
            assertEquals("first letter", journal.value)
            assertEquals(Input.NOTE, journal.input)
            release.countDown()
            await("renamed and saved") { !vault.busy && vault.source == "first letter" }
            assertSame(editor, vault.editor)
            assertEquals("$name-new.md", vault.current?.path)
            onMain { vault.home() }
            await("first closed") { !vault.busy && vault.name.isEmpty() }
            legacyTitle(context, tree, name)
            onMain { vault.open(tree) }
            await("created again") { !vault.busy && vault.naming }
            onMain { vault.changeInput("$name-new"); vault.enterTitle(); vault.changeInput("second") }
            await("name refused") { !vault.busy && vault.error != null }
            assertTrue(vault.editing)
            assertEquals("$name.md", vault.current?.path)
            assertEquals("second", vault.draft?.value)
            onMain { vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
            folder.list()
            assertEquals("first letter", String(folder.read("$name-new.md")))
            assertEquals("second", String(folder.read("$name.md")))
        } finally {
            release.countDown()
            await("finished") { !vault.busy }
            onMain { if (vault.draft?.path?.startsWith(name) == true) vault.endInput(); vault.close(); scope.cancel() }
            folder.list().filter { it.path.startsWith(name) }.forEach { folder.delete(it.path, folder.read(it.path)) }
        }
    }

    @Test fun changesReachTheSearchWithoutRereadingTheFolder() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val word = "w" + UUID.randomUUID().toString().filter { it.isLetterOrDigit() }
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        try {
            onMain { vault.open(tree) }
            await("opened") { vault.name.isNotEmpty() && !vault.busy }
            onMain { vault.create(TextKey.NEW_NOTE, word, "") }
            await("created") { vault.current?.title == word && !vault.busy }
            onMain { vault.enterTitle() }
            await("published") { !vault.creating }
            onMain { vault.finishEditing() }
            await("indexed") { !vault.busy && vault.indexState == IndexState.READY }
            onMain { vault.save("$word in the text") }
            await("saved") { vault.source.startsWith(word) && !vault.busy }
            assertEquals(IndexState.READY, onMain { vault.indexState })
            val note = onMain { vault.current!! }
            val hits = kotlinx.coroutines.runBlocking { vault.search(word) }
            assertEquals(listOf(note.path), hits.map { it.item.path })
            assertTrue(hits.single().snippet.contains("in the text"))
            onMain { vault.refreshIndex(); vault.delete(note) }
            await("answered") { !vault.busy }
            // Refused while loading, or done. Never something in between.
            val refused = onMain { vault.error } == text(TextKey.STILL_LOADING)
            assertEquals(refused, onMain { vault.entries.any { it.path == note.path } })
            await("ready again") { vault.indexState != IndexState.LOADING }
            if (refused) onMain { vault.delete(note) }
            await("deleted") { vault.entries.none { it.path == note.path } && !vault.busy }
        } finally {
            onMain { vault.close(); scope.cancel() }
        }
    }

    @Test fun flushBeforeNavigationAndProtectExternalChanges() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val first = "$name/A.md"
        val other = "$name/B.md"
        folder.create(name, true, byteArrayOf())
        folder.create(first, false, "start".toByteArray())
        folder.create(other, false, "other".toByteArray())
        try {
            onMain { vault.open(tree) }
            await("ready") { !vault.busy && vault.indexState == IndexState.READY }
            fun show(path: String) {
                onMain { vault.select(vault.entries.single { it.path == path }) }
                await(path) { !vault.busy && vault.current?.path == path }
            }
            show(first)
            onMain { vault.beginEditing(0); vault.changeInput("local 1") }
            await("autosave") { vault.source == "local 1" }
            onMain { vault.changeInput("local 2") }
            show(other)
            folder.list()
            assertEquals("local 2", String(folder.read(first)))
            assertEquals("other", String(folder.read(other)))
            show(first)
            onMain { vault.beginEditing(0) }
            folder.write(first, "local 2".toByteArray(), "outside".toByteArray())
            onMain { vault.changeInput("mine"); vault.select(vault.entries.single { it.path == other }) }
            await("conflict") { vault.conflict && !vault.busy }
            assertEquals(first, onMain { vault.current?.path })
            assertEquals("mine", DraftFile(context, tree).read()?.value)
            onMain { vault.resolveConflict(false) }
            await("reload") { !vault.busy && vault.source == "outside" && !vault.conflict }
            folder.list()
            assertEquals("mine", String(folder.read("$name/A 1.md")))
            assertEquals("outside", String(folder.read(first)))
            assertNull(DraftFile(context, tree).read())
            val original = onMain { vault.current!! }
            onMain { vault.delete(original) }
            await("deleted") { !vault.busy && vault.undoOptions.any { it.path == first } }
            onMain { vault.close(); vault.resume() }
            await("reopened") { !vault.busy && vault.undoOptions.any { it.path == first } }
            onMain { vault.undoDelete(vault.undoOptions.single { it.path == first }) }
            await("restored") { !vault.busy && vault.entries.any { it.path == first } }
            folder.list()
            assertEquals("outside", String(folder.read(first)))
            onMain { vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
        } finally {
            onMain { vault.close(); scope.cancel() }
            folder.list().filter { it.path.startsWith("$name/") }.forEach { folder.delete(it.path, folder.read(it.path)) }
            folder.delete(name, null)
        }
    }

    @Test fun reconnectAndExportWithoutCatalog() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val first = "$name.md"
        val output = "$name.txt"
        val saved = Draft(first, "old", "new 🍂", Input.NOTE)
        val draft = DraftFile(context, tree)
        assertNull(draft.read())
        folder.create(first, false, "old".toByteArray())
        folder.create(output, false, byteArrayOf())
        try {
            onMain { vault.open(tree) }
            await("ready") { !vault.busy && vault.indexState == IndexState.READY }
            onMain { vault.delete(vault.entries.single { it.path == first }) }
            await("deleted") { !vault.busy && vault.undoOptions.any { it.path == first } }
            onMain { vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
            draft.write(saved)
            val recent = vault.recents.single { it.tree == tree }
            onMain { vault.remove(recent) }
            await("confirm") { !vault.busy && vault.removing == recent }
            assertTrue(recent in vault.recents)
            val sibling = tree.buildUpon().encodedPath("/tree/primary%3ADifferent%2F" + recent.name).build()
            val provider = tree.buildUpon().authority("other.documents").build()
            assertTrue(sameTree(tree, tree))
            for (wrong in listOf(sibling, provider)) {
                onMain { vault.removing = null; vault.lostAccess = tree; vault.reconnect(wrong) }
                assertEquals(tree, vault.lostAccess)
                assertFalse(vault.busy)
                assertNull(vault.activeTree)
            }
            val data = kotlinx.coroutines.runBlocking { vault.offline(tree) }
            assertEquals(saved, data.draft)
            val copy = data.copies.single { it.originalPath == first }
            assertEquals("old", java.io.File(copy.backupPath).readText())
            onMain { vault.export(folder.uri(output), null, data.draft) }
            await("exported") { !vault.busy }
            assertEquals(saved.value, String(folder.read(output)))
            assertEquals(saved, draft.read())
            draft.clear()
            onMain { vault.reconnect(tree) }
            await("reopened") { !vault.busy && vault.undoOptions.any { it.path == first } }
            onMain { vault.undoDelete(vault.undoOptions.single { it.path == first }) }
            await("restored") { !vault.busy && vault.entries.any { it.path == first } }
            folder.list()
            assertEquals("old", String(folder.read(first)))
            onMain { vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
        } finally {
            onMain { vault.close(); scope.cancel() }
            if (draft.read() == saved) draft.clear()
            folder.list().filter { it.path == first || it.path == output }.forEach { folder.delete(it.path, folder.read(it.path)) }
        }
    }

    @Test fun foregroundRereadsCleanEditorAndPreservesDirtyEditor() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        folder.create(path, false, "initial".toByteArray())
        try {
            onMain { vault.open(tree) }
            await("open") { !vault.busy && vault.entries.any { it.path == path } }
            onMain { vault.select(vault.entries.single { it.path == path }) }
            await("current") { !vault.busy && vault.current?.path == path }
            onMain { vault.beginEditing(2); vault.pause() }
            folder.write(path, "initial".toByteArray(), "later".toByteArray())
            onMain { vault.refreshIndex(); vault.resume(); assertTrue(vault.busy) }
            await("reread") { !vault.busy }
            assertEquals("later", vault.editor?.field?.text.toString())
            assertEquals("later", vault.draft?.expected)
            folder.write(path, "later".toByteArray(), "latest".toByteArray())
            onMain { vault.changeInput("local"); vault.resume() }
            await("conflict") { vault.conflict && !vault.busy }
            assertEquals("local", DraftFile(context, tree).read()?.value)
            assertEquals("latest", String(folder.read(path)))
            onMain { vault.endInput(); vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
        } finally {
            onMain { vault.close(); scope.cancel() }
            folder.delete(path, folder.read(path))
        }
    }

    @Test fun rawTaskDraftRecoversItsDocumentAndConflictKeepsBothVersions() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val folder = Folder(context, tree)
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        val id = UUID.randomUUID().toString()
        val path = "$id.todotxt"
        val original = "Before\r\n(B) Old\r\nAfter"
        val recovered = original.replace("(B) Old", "(A) New +tag @home")
        val external = "Inserted\r\n$recovered"
        folder.create(path, false, original.toByteArray())
        try {
            DraftFile(context, tree).write(Draft(path, original, "(A) New +tag @home", Input.TASK, 1u))
            onMain { vault.open(tree) }
            await("old draft") { !vault.busy && vault.source == recovered }
            assertEquals(recovered, String(folder.read(path)))
            assertEquals("New +tag @home", onMain { vault.taskText })
            folder.write(path, recovered.toByteArray(), external.toByteArray())
            onMain { vault.changeInput("Local"); vault.pause() }
            await("conflict") { vault.conflict && !vault.busy }
            val local = recovered.replace("New +tag @home", "Local")
            assertEquals(local, DraftFile(context, tree).read()?.document())
            onMain { vault.resolveConflict(false) }
            await("reloaded") { !vault.busy && !vault.composing && vault.source == external }
            val copy = folder.list().single { it.path.startsWith(id) && it.path != path }
            assertEquals(local, String(folder.read(copy.path)))
            assertEquals(external, String(folder.read(path)))
            folder.delete(copy.path, local.toByteArray())
            onMain { vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
        } finally {
            onMain { vault.close(); scope.cancel() }
            folder.delete(path, folder.read(path))
        }
    }

    @Test fun reopeningFromHomeFinishesPendingTitleAndBacklinks() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val original = "$name.md"
        val target = "$name-new.md"
        val link = "$name-link.md"
        val journal = DraftFile(context, tree)
        val vault = onMain { Vault(context, scope) }
        try {
            onMain { vault.open(tree) }
            await("ready") { !vault.busy && vault.indexState == IndexState.READY }
            onMain { vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
            folder.create(original, false, byteArrayOf())
            folder.create(link, false, "[[$name]]".toByteArray())
            journal.write(Draft(original, "", "first letters", Input.NOTE, renamingTo = target))
            onMain { vault.open(tree) }
            await("reopened") { !vault.busy }
            await("saved") { vault.source == "first letters" }
            assertEquals(target, vault.current?.path)
            assertNull(vault.error)
            assertFalse(vault.conflict)
            onMain { vault.home() }
            await("closed") { !vault.busy && vault.name.isEmpty() }
            folder.list()
            assertEquals("first letters", String(folder.read(target)))
            assertEquals("[[$name-new]]", String(folder.read(link)))
            assertNull(journal.read())
        } finally {
            onMain { if (vault.draft?.path?.startsWith(name) == true) vault.endInput(); vault.close(); scope.cancel() }
            folder.list().filter { it.path.startsWith(name) }.forEach { folder.delete(it.path, folder.read(it.path)) }
        }
    }

    @Test fun failedPendingTitleKeepsOriginalAndShowsRequestedName() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val folder = Folder(context, tree)
        for (occupied in listOf(true, false)) {
            val name = UUID.randomUUID().toString()
            val original = "$name.md"
            val target = "$name-new.md"
            val scope = MainScope()
            val vault = onMain {
                Vault(context, scope) { step ->
                    if (!occupied && step == "renaming") throw VaultException.Unavailable()
                }
            }
            try {
                folder.create(original, false, byteArrayOf())
                if (occupied) folder.create(target, false, "outside".toByteArray())
                DraftFile(context, tree).write(Draft(original, "", "body", Input.NOTE, renamingTo = target))
                onMain { vault.open(tree) }
                await("reopened") { !vault.busy }
                assertEquals(original, vault.current?.path)
                assertTrue(vault.error.orEmpty().contains(target))
                assertFalse(vault.conflict)
                await("saved") { vault.source == "body" }
                val paths = folder.list().map { it.path }.filter { it.startsWith(name) }
                assertEquals(if (occupied) setOf(original, target) else setOf(original), paths.toSet())
                assertEquals("body", String(folder.read(original)))
                if (occupied) assertEquals("outside", String(folder.read(target)))
            } finally {
                onMain { if (vault.draft?.path == original) vault.endInput(); vault.close(); scope.cancel() }
                folder.list().filter { it.path.startsWith(name) }.forEach { folder.delete(it.path, folder.read(it.path)) }
            }
        }
    }

    @Test fun killedWhileNaming() {
        val args = InstrumentationRegistry.getArguments()
        val path = args.getString("draftPath") ?: return
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val folder = Folder(context, tree)
        val scope = MainScope()
        val name = path.removeSuffix(".title.md")
        val typed = "body $name"
        val killAt = args.getString("killAt")
        fun kill() = android.os.Process.killProcess(android.os.Process.myPid())
        val recovery = args.containsKey("recovery")
        val link = "$name-link.md"
        var armed = recovery
        val vault = onMain {
            Vault(context, scope) { if (armed && killAt == it) kill() }
        }
        if (killAt != null && !recovery) {
            folder.create(link, false, "[[$name]]".toByteArray())
            legacyTitle(context, tree, name)
            onMain { vault.open(tree) }
            await("ready") { !vault.busy && vault.indexState == IndexState.READY }
            await("created") { vault.naming && !vault.busy }
            onMain {
                vault.changeInput("$name.title")
                armed = true
                vault.enterTitle()
                vault.changeInput(typed)
                if (killAt == "before-title") kill()
            }
            await("rename") { !vault.busy }
            fail("Did not reach $killAt")
        } else {
            onMain { vault.resume() }
            await("restored") { !vault.busy }
            if (recovery) fail("Did not reach $killAt on replay")
            assertEquals(path, vault.current?.path)
            assertNull(vault.error)
            assertFalse(vault.conflict)
            await("saved") { vault.source == typed }
            onMain { vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
            onMain { scope.cancel() }
            assertEquals(setOf(path, link), folder.list().map { it.path }.filter { it.startsWith(name) }.toSet())
            assertEquals(typed, String(folder.read(path)))
            assertEquals("[[$name.title]]", String(folder.read(link)))
            assertNull(DraftFile(context, tree).read())
            folder.delete(path, typed.toByteArray())
            folder.delete(link, "[[$name.title]]".toByteArray())
        }
    }

    @Test fun killedDuringInput() {
        val args = InstrumentationRegistry.getArguments()
        val item = args.getString("draftPath") ?: return
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val folder = Folder(context, tree)
        val scope = MainScope()
        val tasks = item.endsWith(".todotxt")
        val blank = item.endsWith(".blank.todotxt")
        val typed = if (blank) "original" else "café 🍊 $item"
        val original = if (tasks) "(B) 2026-01-03 original id:1\r\n\tChild\r\nOther" else "original"
        val expected = if (blank) original.replace("(B)", "(A)") else original.replace("original", typed)
        val killAt = args.getString("killAt")
        fun kill() = android.os.Process.killProcess(android.os.Process.myPid())
        lateinit var vault: Vault
        vault = onMain {
            Vault(context, scope) { step ->
                if (killAt != null && step == "prepared") onMain { vault.changeInput(typed) }
                if (step == killAt) kill()
            }
        }
        if (killAt != null) {
            folder.create(item, false, original.toByteArray())
            onMain { vault.open(tree) }
            await("open") { !vault.busy && vault.indexState == IndexState.READY }
            onMain { vault.select(vault.entries.single { it.path == item }) }
            await("select") { !vault.busy && vault.current?.path == item }
            onMain {
                if (tasks) vault.beginTask(0u) else vault.beginEditing(0)
                if (blank) {
                    vault.changeTask(setTaskPriority(vault.taskTemplate, 0u, "A"), "Changed")
                    vault.changeInput("  ")
                } else vault.changeInput(if (killAt == "input") typed else "intermediate")
                if (killAt == "input") kill()
                vault.background()
            }
            await("first save") { vault.source == original.replace("original", "intermediate") }
            if (killAt == "journaled") kill()
            fail("Did not reach $killAt")
        } else {
            onMain { vault.resume() }
            await("restored") { !vault.busy && vault.current?.path == item }
            assertFalse(onMain { vault.conflict })
            if (tasks) {
                assertEquals(typed, onMain { vault.taskText })
                assertEquals(expected, onMain { vault.draft?.value })
                assertEquals(0uL, onMain { vault.draft?.line })
                await("autosaved") { vault.source == expected }
            }
            onMain { vault.finishEditing() }
            await("saved") { !vault.busy && vault.source == expected }
            folder.list()
            assertEquals(expected, String(folder.read(item)))
            onMain { vault.home() }
            await("home") { vault.name.isEmpty() && !vault.busy }
            onMain { scope.cancel() }
            folder.delete(item, expected.toByteArray())
        }
    }

    @Test fun hiddenFilesDoNotBlockANewTitleOrFolderOperations() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        val folder = Folder(context, tree)
        val root = UUID.randomUUID().toString()
        val hidden = "Hidden".toByteArray()
        folder.create(root, true, byteArrayOf())
        folder.create("$root/.hidden.md", false, hidden)
        folder.create("$root/Books", true, byteArrayOf())
        folder.create("$root/Other", true, byteArrayOf())
        folder.create("$root/Books/.DS_Store", false, hidden)
        try {
            onMain { vault.open(tree) }
            await("ready") { !vault.busy && vault.indexState == IndexState.READY }
            onMain { vault.create(TextKey.NEW_NOTE, "Test", "$root/Books") }
            await("created") { !vault.busy && vault.naming }
            onMain { vault.changeInput("Reading"); vault.enterTitle() }
            await("named") { !vault.busy && !vault.creating }
            assertNull(vault.error)
            assertTrue(vault.editing)
            assertNotNull(vault.editor)
            assertEquals("$root/Books/Reading.md", vault.current?.path)
            onMain { vault.finishEditing() }
            await("closed") { !vault.busy && !vault.composing }
            fun entry(path: String) = vault.entries.single { it.path == "$root/$path" }
            onMain { vault.relocate(entry("Books"), "Shelf") }
            await("renamed") { !vault.busy }
            assertNull(vault.error)
            onMain { vault.relocate(entry("Shelf"), "$root/Other", move = true) }
            await("moved") { !vault.busy }
            assertNull(vault.error)
            onMain { vault.duplicate(entry("Other/Shelf")) }
            await("copied") { !vault.busy }
            assertNull(vault.error)
            assertEquals(2, vault.entries.count { it.path.startsWith("$root/Other/") && it.title == "Reading" })
            onMain { vault.delete(entry("Other/Shelf")) }
            await("refused") { !vault.busy }
            assertEquals(text(TextKey.UNLISTED_CHILDREN), vault.error)
            folder.list()
            assertArrayEquals(hidden, folder.read("$root/Other/Shelf/.DS_Store"))
            assertArrayEquals(hidden, folder.read("$root/.hidden.md"))
            onMain { vault.home() }
            await("home") { vault.name.isEmpty() && !vault.busy }
        } finally {
            onMain { vault.close(); scope.cancel() }
            folder.list().filter { it.path.startsWith("$root/") }.sortedByDescending { it.path.length }.forEach {
                folder.delete(it.path, if (it.folder) null else folder.read(it.path))
            }
            folder.delete(root, null)
        }
    }

    @Test fun busyCacheRetriesWithoutAnErrorScreen() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        val folder = Folder(context, tree)
        val id = UUID.randomUUID().toString().replace("-", "")
        val path = "$id.md"
        folder.create(path, false, id.toByteArray())
        try {
            val key = java.security.MessageDigest.getInstance("SHA-256").digest(tree.toString().toByteArray()).toHexString()
            val lock = context.filesDir.resolve("mobile-vaults/$key/scan.lock")
            lock.parentFile!!.mkdirs()
            lock.createNewFile()
            val flock = com.sun.jna.NativeLibrary.getInstance("c").getFunction("flock")
            android.os.ParcelFileDescriptor.open(lock, android.os.ParcelFileDescriptor.MODE_READ_WRITE).use { fd ->
                val exclusiveNonBlocking = 2 or 4
                assertEquals(0, flock.invokeInt(arrayOf(fd.fd, exclusiveNonBlocking)))
                onMain { vault.open(tree) }
                await("lock timeout") {
                    assertNotEquals(IndexState.ERROR, vault.indexState)
                    vault.cacheWaiting
                }
                assertNull(onMain { vault.error })
                assertEquals(IndexState.LOADING, onMain { vault.indexState })
            }
            await("retried") { !vault.cacheWaiting && vault.indexState == IndexState.READY }
            val hits = kotlinx.coroutines.runBlocking { vault.search(id) }
            assertEquals(path, hits.single().item.path)
            assertNull(onMain { vault.error })
            onMain { vault.home() }
            await("home") { !vault.busy && vault.name.isEmpty() }
        } finally {
            onMain { vault.close(); scope.cancel() }
            folder.delete(path, id.toByteArray())
        }
    }

    @Test fun restoredDraftRequiresConfirmationEvenWhenTheFileMatches() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        DraftFile.migrate(context)
        val local = DraftFile(context, tree)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val draft = Draft(path, "original", "restored 🍂", Input.NOTE)
        val name = digest(tree.toString().toByteArray()) + ".draft"
        val old = java.io.File(context.noBackupFilesDir, name)
        val recovery = java.io.File(context.filesDir, "mobile-recovery")
        val active = java.io.File(recovery, "drafts/$name")
        val marker = java.io.File(context.noBackupFilesDir, "$name.local")
        val other = UUID.randomUUID().toString().toByteArray()
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        assertNull(local.read())
        folder.create(path, false, draft.expected.toByteArray())
        try {
            local.write(draft)
            check(active.renameTo(old))
            DraftFile.migrate(context)
            assertFalse(old.exists())
            assertEquals(draft, local.read())
            val pending = java.io.File(context.noBackupFilesDir, "$name.new")
            check(pending.createNewFile())
            pending.writeBytes(other)
            DraftFile.migrate(context)
            val staged = local.damaged().single { java.io.File(it.backupPath).readBytes().contentEquals(other) }
            assertTrue(java.io.File(staged.backupPath).delete())
            check(old.createNewFile())
            old.writeBytes(other)
            DraftFile.migrate(context)
            DraftFile.migrate(context)
            assertEquals(draft, local.read())
            val extra = local.damaged().single { java.io.File(it.backupPath).readBytes().contentEquals(other) }
            assertTrue(java.io.File(extra.backupPath).delete())
            // The phone restores only mobile-recovery, never the local marker.
            check(marker.delete())
            onMain { vault.open(tree) }
            await("restored draft") { !vault.busy && vault.conflict }
            assertTrue(onMain { vault.restoredDraft })
            assertEquals(draft, onMain { vault.draft })
            assertEquals(draft.value, onMain { vault.editor?.field?.text.toString() })
            assertEquals(draft.expected, String(folder.read(path)))
            assertEquals(draft, local.read())
        } finally {
            onMain { vault.close(); scope.cancel() }
            if (local.read() == draft) local.clear()
            folder.delete(path, draft.expected.toByteArray())
        }
    }

    @Test fun damagedDraftIsQuarantinedAndExportable() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val folder = Folder(context, tree)
        val draft = java.io.File(context.noBackupFilesDir, digest(tree.toString().toByteArray()) + ".draft")
        val export = UUID.randomUUID().toString() + ".bin"
        val conflicts = java.io.File(context.filesDir, "mobile-recovery/conflicts")
        val existing = conflicts.listFiles().orEmpty().toSet()
        check(!draft.exists())
        folder.create(export, false, "before".toByteArray())
        try {
            for (bytes in listOf(byteArrayOf(), "{\"value\":\"cut short".toByteArray())) {
                val scope = MainScope()
                val vault = onMain { Vault(context, scope) }
                check(draft.createNewFile())
                draft.writeBytes(bytes)
                try {
                    onMain { vault.open(tree) }
                    await("open complete") { !vault.busy }
                    assertEquals(tree, onMain { vault.activeTree })
                    assertEquals(text(TextKey.DAMAGED_DRAFT), onMain { vault.error })
                    assertFalse(draft.exists())
                    val copy = kotlinx.coroutines.runBlocking { vault.offline(tree) }.also { assertFalse(it.failed) }
                        .copies.single {
                            val saved = java.io.File(it.backupPath)
                            saved.parentFile == conflicts && saved !in existing && saved.isFile &&
                                saved.name.startsWith(draft.name + ".") && saved.readBytes().contentEquals(bytes)
                        }
                    await("damaged draft in recovery menu") { copy in vault.recoveryCopies }
                    onMain { vault.error = null; vault.export(folder.uri(export), copy) }
                    await("export") { !vault.busy }
                    assertNull(onMain { vault.error })
                    assertArrayEquals(bytes, folder.read(export))
                    assertTrue(java.io.File(copy.backupPath).delete())
                } finally {
                    onMain { vault.close(); scope.cancel() }
                    if (draft.exists() && draft.readBytes().contentEquals(bytes)) draft.delete()
                }
            }
        } finally {
            folder.delete(export, folder.read(export))
        }
    }
}
