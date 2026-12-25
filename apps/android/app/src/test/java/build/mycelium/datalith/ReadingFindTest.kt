package build.mycelium.datalith

import androidx.compose.ui.text.TextRange
import org.junit.Assert.assertEquals
import org.junit.Test

class ReadingFindTest {
    @Test fun decomposedSupplementaryCharactersKeepUtf16Offsets() {
        for (prefix in listOf("𝅗𝅥", "𝅗𝅥", "𝅗𝅥é", "𝅗𝅥🌿")) {
            assertEquals(listOf(TextRange(prefix.length, prefix.length + 3)), (prefix + "Fin").occurrences("fin"))
        }
    }
}
