package build.mycelium.datalith

import android.graphics.Bitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import build.mycelium.datalith.core.Function
import java.io.File
import org.junit.Rule
import org.junit.Test

/**
 * One test per function of the core, along the path a person takes. scripts/mobile/prove.sh runs
 * one and keeps its screenshots as evidence.
 */
class FunctionTests {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    @Test
    fun openDocumentation() {
        val open = compose.onNodeWithTag(Function.OPEN_DOCUMENTATION.name)
        open.assertIsDisplayed()
        keep("before")
        open.performClick()
        compose.onNodeWithText("Datalith Documentation").assertIsDisplayed()
        compose.onNodeWithText("You are reading", substring = true).assertIsDisplayed()
        keep("after")
    }

    /** Saves a screenshot in the app's files/evidence, where prove.sh collects it. */
    private fun keep(name: String) {
        val directory = File(compose.activity.filesDir, "evidence").apply { mkdirs() }
        File(directory, "$name.png").outputStream().use {
            compose.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it)
        }
    }
}
