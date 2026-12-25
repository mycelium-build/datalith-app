package build.mycelium.datalith

import android.net.Uri
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

@RunWith(Parameterized::class)
class SearchLatencyTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("speedTree")?.toUri())
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun firstLayoutDuringIndexingAndAfterwards() {
        val context = compose.activity
        start(context.filesDir.path)
        val fonts = Fonts(context)
        val scope = MainScope()
        val vault = Vault(context, scope)
        fun elapsed(start: Long) = (System.nanoTime() - start) / 1_000_000.0
        fun report(value: String) = Log.i("NameTiming", value)
        try {
            val opening = System.nanoTime()
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(60_000) { !vault.busy }
            assertEquals(4000, vault.entries.count { it.icon == "note" })
            report("tree ms=${elapsed(opening)}")
            compose.runOnIdle { vault.showFiles = false; vault.searching = true }
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Search(vault, true) }
                }
            }
            compose.waitForIdle()
            fun query(term: String) {
                val started = compose.runOnIdle {
                    vault.searchPosition = androidx.compose.foundation.lazy.LazyListState()
                    vault.results = null
                    vault.query = term
                    System.nanoTime()
                }
                compose.waitUntil(20_000) {
                    vault.searchPosition.layoutInfo.visibleItemsInfo.firstOrNull()?.key?.toString()?.startsWith("name:") == true
                }
                report("${vault.indexState} query=$term layout ms=${elapsed(started)} count=${vault.searchPosition.layoutInfo.totalItemsCount}")
            }
            assertEquals(IndexState.LOADING, vault.indexState)
            query("e")
            assertEquals(IndexState.LOADING, vault.indexState)
            compose.runOnIdle { vault.query = "" }
            compose.waitUntil(180_000) { vault.indexState == IndexState.READY }
            report("index ms=${elapsed(opening)} skipped=${vault.skipped.size}")
            for (term in listOf("e", "ex", "exa")) query(term)
            compose.waitUntil(20_000) { vault.results != null }
            compose.runOnIdle { vault.home() }
            compose.waitUntil(20_000) { !vault.busy }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
        }
    }
}
