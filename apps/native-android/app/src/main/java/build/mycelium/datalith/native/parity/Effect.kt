package build.mycelium.datalith.native.parity

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.view.inputmethod.InputMethodManager
import build.mycelium.datalith.core.Effect

// The registry of Effect (architecture §2.5, §12.7): every effect the core asks of the Android
// shell. A new effect fails this build until it is routed here, and EffectRoutingTest checks that
// each one reaches its own handler.

/** The effects that present something: the activity that hosts the app implements them natively. */
interface EffectPresenter {
    fun pickFolder()
    fun pickThemeFile()
    fun share(title: String, text: String, file: String?)
    fun focusEditor(keyboard: Boolean)
    /** A Custom Tab over the app. */
    fun openInApp(url: String)
    /** The screens not moved to the core yet follow a rename, a move or a delete ([to] null). */
    fun pathChanged(from: String, to: String?)
    /** Saves the document's text and answers `Action.DocumentFlushed`. */
    fun flushDocument()
}

/** The effects the system carries out: [ActivitySystem] in the app, a recorder in the tests. */
interface EffectSystem {
    fun copyText(text: String)
    fun openExternal(url: String)
    fun dismissKeyboard()
    fun announce(text: String)
    fun leaveApp()
}

/** Routes [effect] to its handler. */
fun route(effect: Effect, presenter: EffectPresenter, system: EffectSystem) {
    when (effect) {
        Effect.PickFolder -> presenter.pickFolder()
        Effect.PickThemeFile -> presenter.pickThemeFile()
        is Effect.Share -> presenter.share(effect.title, effect.text, effect.file)
        is Effect.CopyText -> system.copyText(effect.text)
        is Effect.OpenUrl ->
            if (effect.inApp) presenter.openInApp(effect.url) else system.openExternal(effect.url)
        is Effect.FocusEditor -> presenter.focusEditor(effect.keyboard)
        Effect.DismissKeyboard -> system.dismissKeyboard()
        is Effect.Announce -> system.announce(effect.text)
        Effect.LeaveApp -> system.leaveApp()
        is Effect.PathChanged -> presenter.pathChanged(effect.from, effect.to)
        Effect.FlushDocument -> presenter.flushDocument()
    }
}

/**
 * Starts [intent], a URL to show: with no app that handles its scheme (no mail app for a
 * `mailto:`), nothing happens, as on iOS.
 */
fun Activity.view(intent: Intent) {
    try {
        startActivity(intent)
    } catch (_: ActivityNotFoundException) {}
}

fun Activity.perform(effect: Effect, presenter: EffectPresenter) =
    route(effect, presenter, ActivitySystem(this))

/** The system side of the effects, on the activity that hosts the app. */
class ActivitySystem(private val activity: Activity) : EffectSystem {
    override fun copyText(text: String) {
        activity.getSystemService(ClipboardManager::class.java)
            ?.setPrimaryClip(ClipData.newPlainText(null, text))
    }

    override fun openExternal(url: String) {
        activity.view(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
    }

    override fun dismissKeyboard() {
        activity.getSystemService(InputMethodManager::class.java)
            ?.hideSoftInputFromWindow(activity.window.decorView.windowToken, 0)
    }

    override fun announce(text: String) {
        activity.window.decorView.announceForAccessibility(text)
    }

    override fun leaveApp() {
        activity.moveTaskToBack(true)
    }
}
