package build.mycelium.datalith.native

import android.os.SystemClock
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.core.EditorSession
import build.mycelium.datalith.core.ReaderView
import build.mycelium.datalith.core.ShellView
import build.mycelium.datalith.core.SidebarView
import build.mycelium.datalith.native.app.DatalithApp
import org.junit.Assert.fail

/** The process's core, as the instrumented tests drive it. */
object Core {
    val app: DatalithApp
        get() =
            InstrumentationRegistry.getInstrumentation().targetContext.applicationContext
                as DatalithApp

    fun dispatch(action: Action) = app.dispatch(action)

    /** What the core shows now. */
    val document: DocumentView
        get() = app.store.document.value

    /** Waits until the core's shell and sidebar satisfy [condition]. */
    fun await(timeout: Long = 15000, condition: (ShellView, SidebarView) -> Boolean) {
        val until = SystemClock.elapsedRealtime() + timeout
        while (!condition(app.store.shell.value, app.store.sidebar.value)) {
            if (SystemClock.elapsedRealtime() > until)
                fail("core never reached the state: ${app.store.shell.value}")
            SystemClock.sleep(50)
        }
    }

    /** Waits until the core's content satisfies [condition]. */
    fun awaitDocument(timeout: Long = 15000, condition: (DocumentView) -> Boolean) {
        val until = SystemClock.elapsedRealtime() + timeout
        while (!condition(document)) {
            if (SystemClock.elapsedRealtime() > until)
                fail("core never reached the content: ${document.path} ${document.body}")
            SystemClock.sleep(50)
        }
    }

    /** Waits until the core shows [path], read (a note in reading, or any other file). */
    fun awaitShown(path: String, timeout: Long = 15000) = awaitDocument(timeout) {
        it.path == path && it.body != DocumentBody.Loading
    }

    /**
     * The editing session of the note the core shows in editing, the one its widget reports to;
     * null when no note is in editing.
     */
    fun editor(): EditorSession? {
        val start = (document.body as? DocumentBody.NoteEditing)?.editor ?: return null
        return app.core.editor()?.takeIf { it.generation() == start.generation }
    }

    /** Whether a note is in editing. */
    val editing: Boolean
        get() = document.body is DocumentBody.NoteEditing

    /** The note in reading the core shows. */
    fun reader(): ReaderView {
        awaitDocument { it.body is DocumentBody.NoteReading }
        return (document.body as DocumentBody.NoteReading).reader
    }

    /** A tap on the first span showing [text] in the note in reading: one follows a link. */
    fun tap(text: String, count: Int = 1) {
        val reader = reader()
        for (block in reader.blocks)
            block.spans.forEachIndexed { index, span ->
                if (span.text == text) {
                    dispatch(
                        Action.ReaderTapped(block.id, index.toUInt(), span.sourceStart, count.toUInt())
                    )
                    return
                }
            }
        fail("no span $text in ${document.path}")
    }

    /** Whether the content bar offers [command] enabled now. */
    fun offers(command: CommandId) =
        app.store.bars.value.let { bars ->
            bars.visible && bars.bar.items.any { it.command == command && it.enabled }
        }

    /**
     * The bundled documentation open, with [file] current when given. The first run offers only
     * Open folder, so a test with no vault yet gets there through a walk state.
     */
    fun openDocumentation(file: String? = null) {
        await { shell, _ -> !shell.loading }
        if (app.store.shell.value.vaultSession == null) {
            show("sidebar.read_only")
        } else {
            dispatch(Action.Command(CommandId.VAULT_SWITCH))
            dispatch(Action.Command(CommandId.VAULT_OPEN_DOCUMENTATION))
        }
        await { shell, sidebar -> shell.vaultSession != null && sidebar.readOnly != null }
        dispatch(Action.DrawerSettled(false))
        if (file != null) {
            dispatch(Action.FileOpened(file))
            awaitShown(file)
        }
    }

    /** A state of the parity walk: a writable copy of the documentation for most. */
    fun show(step: String) {
        await { shell, _ -> !shell.loading }
        dispatch(Action.ParityShow(step))
    }
}
