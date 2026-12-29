package build.mycelium.datalith

import androidx.compose.ui.text.*
import org.junit.Assert.*
import org.junit.Test

class ExcerptTest {
    @Test fun imageWidthIsNotACaption() {
        assertEquals("légende", readableExcerpt(AnnotatedString("![[photo.png|300]] légende"), "note").text)
    }

    @Test fun datesInsideTaskTextStayVisible() {
        val task = "(A) Call 2026-12-01 team about 2027-01-05 launch"
        assertEquals(task, readableExcerpt(AnnotatedString(task), "todo").text)
    }

    @Test fun preservesLiteralsAndTheHighlightedLinkDestination() {
        val price = "Price -120 and 2**10 > 8, #budget. Before a --- break."
        val raw = buildAnnotatedString {
            append("$price **More** [Park](https://")
            withStyle(SpanStyle()) { append("fernway") }
            append(")")
        }
        val excerpt = readableExcerpt(raw, "note")
        assertEquals("$price More Park https://fernway", excerpt.text)
        val hit = excerpt.spanStyles.single()
        assertEquals("fernway", excerpt.text.substring(hit.start, hit.end))
    }

    @Test fun flattenedSearchResultsKeepTheHit() {
        fun check(raw: String, shown: String, term: String = "Basilic", icon: String = "note") {
            val start = raw.indexOf(term)
            val text = buildAnnotatedString {
                append(raw)
                addStyle(SpanStyle(), start, start + term.length)
            }
            val result = readableExcerpt(text, icon)
            assertEquals(shown, result.text)
            val hit = result.spanStyles.single()
            assertEquals(term, result.text.substring(hit.start, hit.end))
        }

        check("## Au jardin Voir [[Jardin]] et [[Basilic…", "Au jardin Voir Jardin et Basilic…")
        check("…Balcon]], et la suite est dans [[Hiver]].", "…Balcon, et la suite est dans Hiver.", "Balcon")
        check("…devient lourd. ### Ce qui a marché - Tomates - Basilic",
            "…devient lourd. Ce qui a marché - Tomates - Basilic")
        check("…Fraise | 2 avril | 1,1 kg | | Basilic | 1 mai | ## Le potager ![Le potager…",
            "…Fraise · 2 avril · 1,1 kg · Basilic · 1 mai · Le potager Le potager…")
        check("| Rent | -120 |", "Rent · -120", "-120")
        check("| Plante | Poids | |---|:--:| | Basilic | 0,3 kg |", "Plante · Poids · Basilic · 0,3 kg")
        val literal = "speed > 30, 2**10, #budget, 3 * 12, Paris - Lyon"
        check(literal, literal, "#budget")
        check("…téléphone (C) 2026-05-09 Prendre des tomates et du basilic +jardin",
            "…téléphone · Prendre des tomates et du basilic +jardin", "basilic", "todo")
        check("…The orchard in June](Orchard%20in%20June.png) > Water", "…The orchard in June Water", "orchard")
        check("look at [the forecast](https://example…", "look at the forecast…", "forecast")
        check("A | B", "A | B", "B")
    }
}
