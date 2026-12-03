package build.mycelium.datalith.native.parity

import build.mycelium.datalith.core.Effect
import org.junit.Assert.assertEquals
import org.junit.Test

/** Each Effect reaches its own handler: none is dropped, none lands on another's. */
class EffectRoutingTest {
    private class Recorder : EffectPresenter, EffectSystem {
        val calls = mutableListOf<String>()

        override fun pickFolder() { calls += "pickFolder" }
        override fun pickThemeFile() { calls += "pickThemeFile" }
        override fun share(title: String, text: String, file: String?) {
            calls += "share($title,$text,$file)"
        }
        override fun focusEditor(keyboard: Boolean) { calls += "focusEditor($keyboard)" }
        override fun openInApp(url: String) { calls += "openInApp($url)" }
        override fun pathChanged(from: String, to: String?) { calls += "pathChanged($from,$to)" }
        override fun flushDocument() { calls += "flushDocument" }
        override fun copyText(text: String) { calls += "copyText($text)" }
        override fun openExternal(url: String) { calls += "openExternal($url)" }
        override fun dismissKeyboard() { calls += "dismissKeyboard" }
        override fun announce(text: String) { calls += "announce($text)" }
        override fun leaveApp() { calls += "leaveApp" }
    }

    /** One sample per variant, with the one call it must make. */
    private val samples: List<Pair<Effect, String>> = listOf(
        Effect.PickFolder to "pickFolder",
        Effect.PickThemeFile to "pickThemeFile",
        Effect.Share("t", "x", "f") to "share(t,x,f)",
        Effect.CopyText("c") to "copyText(c)",
        Effect.OpenUrl("u", true) to "openInApp(u)",
        Effect.OpenUrl("v", false) to "openExternal(v)",
        Effect.FocusEditor(true) to "focusEditor(true)",
        Effect.DismissKeyboard to "dismissKeyboard",
        Effect.Announce("a") to "announce(a)",
        Effect.LeaveApp to "leaveApp",
        Effect.PathChanged("a", "b") to "pathChanged(a,b)",
        Effect.FlushDocument to "flushDocument",
    )

    @Test
    fun everyEffectReachesItsHandler() {
        val variants = Effect::class.java.declaredClasses
            .filter { Effect::class.java.isAssignableFrom(it) && it != Effect::class.java }
            .map { it.simpleName }
            .toSortedSet()
        assertEquals(
            "a sample per Effect variant",
            variants,
            samples.map { it.first.javaClass.simpleName }.toSortedSet(),
        )
        for ((effect, call) in samples) {
            val recorder = Recorder()
            route(effect, recorder, recorder)
            assertEquals("$effect", listOf(call), recorder.calls)
        }
    }
}
