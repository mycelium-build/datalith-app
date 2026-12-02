package build.mycelium.datalith.native.parity

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.view.inputmethod.InputMethodManager
import build.mycelium.datalith.core.Effect

// The registry of Effect (architecture §2.5, §12.7): every effect the core asks of the Android
// shell. A new effect fails this build until it is routed here.

/** The effects that present something: the activity that hosts the app implements them natively. */
interface EffectPresenter {
    fun pickFolder()
    fun pickThemeFile()
    fun share(title: String, text: String, file: String?)
    fun focusEditor(keyboard: Boolean)
    /** A Custom Tab over the app. */
    fun openInApp(url: Uri)
}

fun Activity.perform(effect: Effect, presenter: EffectPresenter) {
    when (effect) {
        Effect.PickFolder -> presenter.pickFolder()
        Effect.PickThemeFile -> presenter.pickThemeFile()
        is Effect.Share -> presenter.share(effect.title, effect.text, effect.file)
        is Effect.CopyText ->
            getSystemService(ClipboardManager::class.java)
                ?.setPrimaryClip(ClipData.newPlainText(null, effect.text))
        is Effect.OpenUrl -> {
            val url = Uri.parse(effect.url)
            if (effect.inApp) presenter.openInApp(url)
            else startActivity(Intent(Intent.ACTION_VIEW, url))
        }
        is Effect.FocusEditor -> presenter.focusEditor(effect.keyboard)
        Effect.DismissKeyboard ->
            getSystemService(InputMethodManager::class.java)
                ?.hideSoftInputFromWindow(window.decorView.windowToken, 0)
        is Effect.Announce -> window.decorView.announceForAccessibility(effect.text)
        Effect.LeaveApp -> moveTaskToBack(true)
    }
}
