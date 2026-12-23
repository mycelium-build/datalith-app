package build.mycelium.datalith

import android.net.Uri
import android.util.Log
import android.view.Choreographer
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.performTextInput
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** Opt in with -e measure <persisted tree URI> for the generated Study scratch vault. */
@RunWith(Parameterized::class)
class TimingTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("measure")?.toUri())
    }

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun timeLargeVault() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val start = System.nanoTime()
        fun elapsed(from: Long) = (System.nanoTime() - from) / 1_000_000
        val provider = Folder(context, tree)
        kotlinx.coroutines.runBlocking { provider.scanning { MobileVault(provider, false).use { session ->
            assertEquals(2000, session.entries().count { it.icon == "note" })
            val treeMs = elapsed(start)
            session.openCatalog(tree.toString()).use { index ->
                while (index.state() == IndexState.LOADING) Thread.sleep(10)
                assertEquals(IndexState.READY, index.state())
                val openMs = elapsed(start)
                awaitVerified(index)
                val refresh = System.nanoTime()
                index.refresh()
                while (index.state() == IndexState.LOADING) Thread.sleep(10)
                assertEquals(IndexState.READY, index.state())
                val refreshMs = elapsed(refresh)
                awaitVerified(index)
                val search = System.nanoTime()
                assertTrue(index.search("chestnut").isNotEmpty())
                android.util.Log.i("VaultTiming", "tree=$treeMs open=$openMs refresh=$refreshMs search=${elapsed(search)} ms")
            }
            session.openCatalog(tree.toString()).use { index ->
                val warm = System.nanoTime()
                val path = "Study 0.md"
                val read = System.nanoTime()
                val initial = session.readText(path)
                val readMs = elapsed(read)
                assertEquals("# Research 0\n\nWe found a chestnut tree on field trip 0.\n", initial)
                val save = System.nanoTime()
                val updated = initial + UUID.randomUUID().toString()
                session.save(path, initial, updated)
                val saveMs = elapsed(save)
                assertEquals(updated, session.readText(path))
                val state = index.state()
                session.save(path, updated, initial)
                while (index.state() == IndexState.LOADING) Thread.sleep(10)
                assertEquals(IndexState.READY, index.state())
                android.util.Log.i("VaultTiming", "read=$readMs save=$saveMs during=$state warm=${elapsed(warm)} ms")
            }
        } } }
    }

    @Test fun compareReaders() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val provider = Folder(context, tree)
        for (limit in listOf(4, 8, 8, 4)) {
            val permits = java.util.concurrent.Semaphore(limit)
            val read = java.util.concurrent.atomic.AtomicInteger()
            val capped = object : DocumentProvider by provider {
                override fun list() = provider.list().map { it.copy(weakMetadata = false) }
                override fun read(path: String): ByteArray {
                    permits.acquire()
                    try {
                        return provider.read(path).also { read.incrementAndGet() }
                    } finally {
                        permits.release()
                    }
                }
            }
            MobileVault(capped, false).use { session ->
                assertEquals(2000, session.entries().count { it.icon == "note" })
                val path = "Study 0.md"
                val initial = session.readText(path)
                assertEquals("# Research 0\n\nWe found a chestnut tree on field trip 0.\n", initial)
                val updated = initial + UUID.randomUUID().toString()
                runBlocking {
                    provider.scanning {
                        val start = System.nanoTime()
                        session.openCatalog(tree.toString()).use { index ->
                            while (read.get() < 50 && index.state() == IndexState.LOADING) Thread.sleep(5)
                            assertEquals(IndexState.LOADING, index.state())
                            val save = System.nanoTime()
                            session.save(path, initial, updated)
                            val saved = (System.nanoTime() - save) / 1e6
                            assertEquals(updated, session.readText(path))
                            session.save(path, updated, initial)
                            while (index.state() == IndexState.LOADING) Thread.sleep(10)
                            val duration = (System.nanoTime() - start) / 1e6
                            assertEquals(IndexState.READY, index.state())
                            assertTrue(index.search("chestnut").isNotEmpty())
                            assertTrue(read.get() >= 2000)
                            Log.i("VaultTiming", "readers=$limit total=$duration save=$saved reads=${read.get()}")
                        }
                    }
                }
            }
        }
    }

    @Test fun guardedSaves() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val checkpoints = mutableListOf<Pair<String, Long>>()
        val provider = Folder(context, tree) { checkpoints.add(it to System.nanoTime()) }
        val cold = object : DocumentProvider by provider {
            override fun list() = provider.list().map { it.copy(weakMetadata = false) }
        }
        val files = mapOf(50 to "F50/", 500 to "F500/", 2000 to "")
        MobileVault(cold, false).use { session ->
            val entries = session.entries()
            for ((count, folder) in files) {
                val path = folder + "Study 0.md"
                assertEquals(count, entries.count { it.parent == folder.trimEnd('/') })
                val initial = session.readText(path)
                assertEquals("# Research 0\n\nWe found a chestnut tree on field trip 0.\n", initial)
                val updated = initial + UUID.randomUUID().toString()
                fun sample(index: MobileCatalog, phase: IndexState) {
                    val times = mutableListOf<Long>()
                    var expected = initial
                    var slowest = ""
                    try {
                        while (times.size < 20 && index.state() == phase) {
                            val value = if (expected == initial) updated else initial
                            checkpoints.clear()
                            val from = System.nanoTime()
                            session.save(path, expected, value)
                            val end = System.nanoTime()
                            if (end - from > (times.maxOrNull() ?: 0L)) {
                                slowest = (checkpoints + ("saved" to end)).joinToString { (key, at) ->
                                    "$key=${(at - from) / 1_000_000}"
                                }
                            }
                            times.add(end - from)
                            expected = value
                            assertEquals(value, session.readText(path))
                        }
                    } finally {
                        if (expected != initial) session.save(path, expected, initial)
                    }
                    assertEquals(20, times.size)
                    times.sort()
                    val median = (times[9] + times[10]) / 2_000_000.0
                    Log.i("VaultTiming", "siblings=$count state=$phase n=20 median=$median worst=${times.last() / 1e6} ms $slowest")
                }
                session.openCatalog("$tree/timing/$count").use { index ->
                    runBlocking {
                        provider.scanning {
                            sample(index, IndexState.LOADING)
                            while (index.state() == IndexState.LOADING) Thread.sleep(10)
                        }
                    }
                    sample(index, IndexState.READY)
                }
            }
        }
    }

    private fun awaitVerified(index: MobileCatalog) {
        val deadline = android.os.SystemClock.elapsedRealtime() + 120_000
        while (index.state() == IndexState.LOADING) {
            assertTrue(android.os.SystemClock.elapsedRealtime() < deadline)
            Thread.sleep(25)
        }
        assertEquals(IndexState.READY, index.state())
        while (true) {
            val progress = index.verificationRemaining()
            assertNotEquals(VerificationState.FAILED, progress.state)
            if (progress.state == VerificationState.FINISHED) {
                assertEquals(0uL, progress.remaining)
                assertTrue(index.skippedFiles().isEmpty())
                return
            }
            assertTrue("verification timed out", android.os.SystemClock.elapsedRealtime() < deadline)
            Thread.sleep(25)
        }
    }

    @Test fun quickRefresh() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val provider = Folder(context, tree)
        val original = (1..100).associate { i ->
            val path = "Study $i.md"
            path to "# Research $i\n\nWe found a ${if (i % 100 == 0) "chestnut" else "beech"} tree on field trip $i.\n"
        }
        fun replace(path: String, expected: String, value: String) {
            assertEquals(expected, String(provider.read(path)))
            val stream = context.contentResolver.openOutputStream(provider.uri(path), "wt")
            requireNotNull(stream).use { it.write(value.toByteArray()) }
        }
        MobileVault(provider, false).use { session ->
            val listing = provider.list()
            assertEquals(2000, listing.size)
            assertTrue(listing.all { it.weakMetadata && it.revision == null })
            val witness = listing.single { it.path == "Study 1999.md" }
            context.getSharedPreferences("timing", 0).edit().putLong("modified", requireNotNull(witness.modifiedNs)).apply()
            runBlocking {
                provider.scanning {
                    session.openCatalog(tree.toString()).use { index ->
                        awaitVerified(index)
                        for (count in listOf(0, 1, 100)) {
                            val changed = mutableMapOf<String, String>()
                            try {
                                for ((path, old) in original.entries.take(count)) {
                                    val new = old + "changed$count\n"
                                    replace(path, old, new)
                                    changed[path] = new
                                }
                                val start = System.nanoTime()
                                index.refresh()
                                while (index.state() == IndexState.LOADING) Thread.sleep(10)
                                val ready = (System.nanoTime() - start) / 1e6
                                assertEquals(IndexState.READY, index.state())
                                val remaining = index.verificationRemaining().remaining
                                assertTrue(remaining > 0uL)
                                if (count != 0) assertTrue(index.search("changed$count").isNotEmpty())
                                awaitVerified(index)
                                Log.i("VaultTiming", "changes=$count ready=$ready remaining=$remaining finished=${(System.nanoTime() - start) / 1e6} ms")
                            } finally {
                                for ((path, new) in changed) replace(path, new, original.getValue(path))
                            }
                        }
                    }
                }
            }
        }
    }

    @Test fun restoredDate() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val provider = Folder(context, tree)
        val path = "Study 1999.md"
        val expected = "# Research 1999\n\nWe found a beech tree on field trip 1999.\n"
        val replacement = expected.replace("beech", "mango")
        val item = provider.list().single { it.path == path }
        assertEquals(context.getSharedPreferences("timing", 0).getLong("modified", -1L), item.modifiedNs)
        assertEquals(expected.length.toULong(), item.sizeBytes)
        assertEquals(replacement, String(provider.read(path)))
        MobileVault(provider, false).use { session ->
            session.openCatalog(tree.toString()).use { index ->
                index.setVerificationPaused(true)
                while (index.state() == IndexState.LOADING) Thread.sleep(10)
                assertEquals(VerificationState.PAUSED, index.verificationRemaining().state)
                assertTrue(index.search("mango").none { it.item.path == path })
                assertThrows(VaultException.Conflict::class.java) { session.save(path, expected, "mine") }
                assertEquals(replacement, session.readText(path))
                index.setVerificationPaused(false)
                awaitVerified(index)
                assertTrue(index.search("mango").any { it.item.path == path })
            }
        }
    }

    @Test fun continuousInput() {
        val args = InstrumentationRegistry.getArguments()
        val path = requireNotNull(args.getString("draftPath"))
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val folder = Folder(context, tree)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val count = args.getString("typed")?.toInt()
        fun letter(i: Int) = ('a' + i % 26).toString()
        if (count == null) {
            folder.create(path, false, byteArrayOf())
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.entries.isNotEmpty() }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            compose.runOnIdle { vault.beginEditing(0) }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Document(vault) }
                }
            }
            val field = compose.onNode(hasSetTextAction())
            compose.waitForIdle()
            var length = 0
            val start = android.os.SystemClock.elapsedRealtime()
            while (android.os.SystemClock.elapsedRealtime() - start < 30_000) {
                field.performTextInput(letter(length++))
            }
            Log.i("VaultTiming", "input=$path typed=$length provider=${vault.source.length}")
            android.os.Process.killProcess(android.os.Process.myPid())
        } else {
            val expected = (0 until count).joinToString("") { letter(it) }
            compose.runOnIdle { vault.resume() }
            compose.waitUntil(15_000) { !vault.busy && vault.current?.path == path }
            assertEquals(expected, vault.draft?.value ?: vault.source)
            compose.runOnIdle { vault.finishEditing() }
            compose.waitUntil(10_000) { !vault.busy && !vault.editing }
            folder.list()
            assertEquals(expected, String(folder.read(path)))
            compose.runOnIdle { vault.home() }
            compose.waitUntil(5_000) { vault.name.isEmpty() }
            folder.delete(path, expected.toByteArray())
            scope.cancel()
        }
    }

    @Test fun typingDuringSaves() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val fonts = Fonts(context)
        val times = mutableListOf<Long>()
        val frames = object : Choreographer.FrameCallback {
            override fun doFrame(frameTimeNanos: Long) {
                times.add(frameTimeNanos)
                Choreographer.getInstance().postFrameCallback(this)
            }
        }
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(30_000) { !vault.busy && vault.entries.isNotEmpty() }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == "Study 0.md" }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == "Study 0.md" }
            compose.waitUntil(20_000) { vault.verifying }
            val initial = vault.source
            assertEquals("# Research 0\n\nWe found a chestnut tree on field trip 0.\n", initial)
            compose.runOnIdle { vault.beginEditing(initial.length) }
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Document(vault) }
                }
            }
            val field = compose.onNode(hasSetTextAction())
            compose.waitForIdle()
            assertTrue(vault.verifying)
            val index = requireNotNull(vault.catalog)
            compose.waitUntil(5_000) { index.verificationRemaining().state == VerificationState.RUNNING }
            val typed = StringBuilder()
            compose.runOnUiThread { Choreographer.getInstance().postFrameCallback(frames) }
            val generation = vault.generation
            repeat(80) {
                val letter = ('a' + it % 26).toString()
                field.performTextInput(letter)
                typed.append(letter)
                if (it == 0) {
                    val first = index.verificationRemaining()
                    Log.i("VaultTiming", "first key: ${first.state} ${first.remaining}")
                    assertEquals(VerificationState.PAUSED, first.state)
                    Thread.sleep(650)
                    val gap = index.verificationRemaining()
                    Log.i("VaultTiming", "650 ms word gap: ${gap.state} ${gap.remaining}")
                    assertEquals(VerificationState.PAUSED, gap.state)
                    assertEquals(first.remaining, gap.remaining)
                }
                assertEquals(VerificationState.PAUSED, index.verificationRemaining().state)
                if (it % 8 == 0) compose.runOnUiThread { vault.background() }
                Thread.sleep(35)
            }
            compose.runOnUiThread { Choreographer.getInstance().removeFrameCallback(frames) }
            val gaps = times.zipWithNext { a, b -> (b - a) / 1e6 }.sorted()
            Log.i("VaultTiming", "frames=${gaps.size} over25ms=${gaps.count { it > 25 }} p95=${gaps[gaps.size * 95 / 100]} worst=${gaps.last()} saves=${vault.generation - generation}")
            compose.waitUntil(5_000) { index.verificationRemaining().state == VerificationState.RUNNING }
            compose.runOnIdle { vault.finishEditing() }
            compose.waitUntil(15_000) { !vault.editing && !vault.busy }
            assertEquals(initial + typed, vault.source)
            val provider = Folder(context, tree)
            provider.list()
            val path = "Study 0.md"
            assertEquals(vault.source, String(provider.read(path)))
            provider.write(path, vault.source.toByteArray(), initial.toByteArray())
            compose.runOnIdle { vault.home() }
            compose.waitUntil(5_000) { vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { Choreographer.getInstance().removeFrameCallback(frames); vault.close(); scope.cancel() }
        }
    }
}
