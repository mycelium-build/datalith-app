package build.mycelium.datalith

import android.graphics.Bitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import java.io.File
import org.junit.Rule
import org.junit.Test

class FunctionTests {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    @Test
    fun openDocumentation() {
        val open = compose.onNodeWithText("Open documentation")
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
