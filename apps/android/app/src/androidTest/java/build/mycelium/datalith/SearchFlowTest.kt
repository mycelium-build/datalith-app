package build.mycelium.datalith

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import org.junit.Rule
import org.junit.Test

class SearchFlowTest {
    @get:Rule val compose = createAndroidComposeRule<MainActivity>()

    @Test fun searchAndReturnToTheSameResults() {
        compose.onNodeWithText("Open documentation").performClick()
        val search = hasContentDescription("Search")
        fun await(matcher: SemanticsMatcher) {
            compose.waitUntil(15_000) { compose.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() }
        }
        await(search)
        compose.onNode(search).performClick()
        val field = compose.onNode(hasSetTextAction())
        field.assertIsFocused().performTextInput("zxzxzxzxzx")
        await(hasText("No files match your query"))
        field.performTextReplacement("markdown")
        val match = hasText("Markdown") and hasClickAction()
        await(match)
        compose.onAllNodes(match)[0].performClick()
        await(search)
        compose.onNode(search).performClick()
        compose.onNode(hasSetTextAction()).assertTextContains("markdown")
        compose.onAllNodes(match)[0].assertIsDisplayed()
    }
}
