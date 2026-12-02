package build.mycelium.datalith.native

import android.os.SystemClock
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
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

    /** Waits until the core's shell and sidebar satisfy [condition]. */
    fun await(timeout: Long = 15000, condition: (ShellView, SidebarView) -> Boolean) {
        val until = SystemClock.elapsedRealtime() + timeout
        while (!condition(app.store.shell.value, app.store.sidebar.value)) {
            if (SystemClock.elapsedRealtime() > until)
                fail("core never reached the state: ${app.store.shell.value}")
            SystemClock.sleep(50)
        }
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
            await { shell, _ -> shell.currentFile == file }
        }
    }

    /** A state of the parity walk: a writable copy of the documentation for most. */
    fun show(step: String) {
        await { shell, _ -> !shell.loading }
        dispatch(Action.ParityShow(step))
    }
}
