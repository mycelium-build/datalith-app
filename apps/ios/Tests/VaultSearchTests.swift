import Testing

@testable import DatalithDuo

@Test func searchExcerptsKeepValuesAndCleanClippedMarkup() {
  let pairs = [
    ("…The orchard in June](Orchard%20in%20June.png) > Water", "…The orchard in June Water"),
    ("look at [the forecast](https://example…", "look at the forecast…"),
    ("![[photo.png|300]] légende", "légende"),
    ("…Balcon]], et la suite est dans [[Hiver]].", "…Balcon, et la suite est dans Hiver."),
    ("## Au jardin Voir [[Jardin]] et [[Basilic…", "Au jardin Voir Jardin et Basilic…"),
    ("…devient lourd. ### Ce qui a marché - Tomates - Basilic", "…devient lourd. Ce qui a marché - Tomates - Basilic"),
    ("…Fraise | 2 avril | 1,1 kg | | Basilic | 1 mai | ## Le potager ![Le potager…",
      "…Fraise · 2 avril · 1,1 kg · Basilic · 1 mai · Le potager Le potager…"),
    ("| Rent | -120 |", "Rent · -120"),
    ("| Plante | Poids | |---|:--:| | Basilic | 0,3 kg |", "Plante · Poids · Basilic · 0,3 kg"),
  ]
  for (raw, shown) in pairs { #expect(searchExcerpt(raw) == shown) }
  #expect(searchExcerpt("## Au jardin  Voir [[Jardin]] et [[Basilic…", terms: ["Balcon", "Basilic"])
    == "Au jardin Voir Jardin et Basilic… · Balcon")
  let values = "speed > 30, 2**10, #budget, 3 * 12, Paris - Lyon"
  #expect(searchExcerpt(values) == values)
  #expect(searchExcerpt("…téléphone (C) 2026-05-09 Prendre des tomates et du basilic +jardin", task: true)
    == "…téléphone · Prendre des tomates et du basilic +jardin")
  let dated = "(A) Call 2026-12-01 team about 2027-01-05 launch"
  #expect(searchExcerpt(dated, task: true) == dated)
  #expect(searchExcerpt("A | B") == "A | B")
  #expect(searchExcerpt("[Invoice](invoice-march.pdf)", terms: ["march"]).contains("march"))
}
