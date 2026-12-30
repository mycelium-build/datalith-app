package build.mycelium.datalith

import android.content.pm.ActivityInfo
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Entry
import kotlin.random.Random
import org.junit.Assert.*
import org.junit.Test

class SourceFieldTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val entry = Entry("Garden.md", "", "Garden", "note", false, true)

    private fun field(source: String, yaml: Boolean = false): SourceField {
        val draft = Draft(Page(entry, source = source), 0)
        return SourceField(instrumentation.targetContext, draft, yaml).apply { style(Colors(false)) }
    }

    private fun styles(text: Spanned) = text.getSpans(0, text.length, Any::class.java).mapNotNull {
        val value = when (it) {
            is ForegroundColorSpan -> "ink ${it.foregroundColor}"
            is StyleSpan -> "style ${it.style}"
            else -> return@mapNotNull null
        }
        Triple(text.getSpanStart(it), text.getSpanEnd(it), value)
    }.sortedWith(compareBy({ it.first }, { it.second }))

    @Test fun displayChangesKeepTheEditorAndSelection() = instrumentation.runOnMainSync {
        val context = instrumentation.targetContext
        val activity = android.content.ComponentName(context, MainActivity::class.java)
        val handled = context.packageManager.getActivityInfo(activity, 0).configChanges
        val changes = ActivityInfo.CONFIG_UI_MODE or ActivityInfo.CONFIG_FONT_SCALE or
            ActivityInfo.CONFIG_DENSITY or ActivityInfo.CONFIG_SCREEN_SIZE or
            ActivityInfo.CONFIG_ORIENTATION
        assertEquals(changes, handled and changes)
        if (android.os.Build.VERSION.SDK_INT >= 31) {
            assertTrue(handled and ActivityInfo.CONFIG_FONT_WEIGHT_ADJUSTMENT != 0)
        }

        val editor = field("A draft")
        editor.text.append(" in progress")
        editor.setSelection(2, 7)
        val editable = editor.text
        editor.dispatchConfigurationChanged(android.content.res.Configuration(context.resources.configuration).apply {
            fontScale = 1.3f
        })
        editor.style(Colors(true))
        assertSame(editable, editor.text)
        assertEquals("A draft in progress", editor.text.toString())
        assertEquals(2, editor.selectionStart)
        assertEquals(7, editor.selectionEnd)
        editor.insert("note")
        assertEquals("A note in progress", editor.text.toString())
    }

    @Test fun anEditLeavesDistantSpansInPlace() = instrumentation.runOnMainSync {
        val text = field("## First\nBody\n## Last").text
        val last = text.getSpans(15, text.length, StyleSpan::class.java).single()
        text.insert(10, "new")
        assertTrue(text.getSpanStart(last) > 0)
    }

    @Test fun editsMatchFullColoring() = instrumentation.runOnMainSync {
        val random = Random(860)
        val seed = "---\ntitle: **Seeds**\n---\n## Flowers\n[[Iris]]\n```\n- [ ] **Blue**\n```\n"
        val changes = listOf("", " ", "\n", "\r\n", "---\n", "# ", "**", "[[a]]", "x: 2", "true", "'a'", "```", "🌿")
        for (yaml in listOf(false, true)) {
            val text = field(seed, yaml).text
            val reference = field("", yaml)
            repeat(1000) { step ->
                if (step % 50 == 0) text.replace(0, text.length, seed)
                val from = random.nextInt(text.length + 1)
                val end = from + random.nextInt(minOf(9, text.length - from) + 1)
                text.replace(from, end, changes.random(random))
                reference.setText(text.toString())
                reference.style(Colors(false))
                assertEquals("edit $step at $from..$end, yaml=$yaml", styles(reference.text), styles(text))
            }
        }
    }
}
