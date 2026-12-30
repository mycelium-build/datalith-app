// Run in the pinned desktop checkout exported by scripts/mobile/build-clipper.sh --check.
import assert from "node:assert/strict"
import { readFileSync, writeFileSync } from "node:fs"
import vm from "node:vm"
import { parseHTML, DOMParser } from "linkedom"
import { rolldown } from "rolldown"

// Execute the actual panel's draft and save expressions without its UI or browser transport.
const panel = readFileSync("src/content/panel/panel.ts", "utf8")
function between(start, end) {
    const from = panel.indexOf(start)
    const to = panel.indexOf(end, from)
    assert(from >= 0 && to > from)
    return panel.slice(from, to)
}
writeFileSync("reference.ts", `
    import { captureContext } from "./src/lib/extract"
    import { DEFAULT_SETTINGS as settings } from "./src/lib/settings-schema"
    import { DEFAULT_TEMPLATE as template } from "./src/lib/templates"
    import { ClipRenderer } from "./src/content/panel/clip-renderer"
    import { renderTemplate } from "./src/lib/template"
    export async function save(selection) {
        const url = document.URL
        const context = captureContext(document, url, { selection, highlights: [] })
        const renderer = new ClipRenderer(settings, { ...context })
        renderer.useTemplate(template)
        ${between("const draft = renderer.draft(", "        try {")}
        ${between("state.title = await renderTemplate(", "        } catch")}
        let note
        ${between("const options = renderer.save()", "        } catch")}
        return { ...note, raw: context.content }
    }
`)
const reference = await rolldown({ input: "reference.ts", platform: "browser" })
const { output } = await reference.generate({ format: "iife", name: "Desktop", codeSplitting: false })
const mobile = readFileSync("PageMetadata.js", "utf8")
const paragraph = "<p>A seed needs water, air and warmth to germinate. Keep the soil moist until the first leaves appear.</p>"
const fixtures = [
    ["article", paragraph, "first leaves"],
    ["links and images", paragraph + '<p><a href="soil">Soil</a><img src="/bed.png" alt="Bed"></p>', "https://example.org/garden/soil"],
    ["table", paragraph + "<table><tr><th>Season</th><th>Plant</th></tr><tr><td>May</td><td>Pea</td></tr></table>", "|"],
    ["code", paragraph + '<pre><code class="language-js">let seeds = 4;</code></pre>', "let seeds = 4;"],
    ["selection", paragraph, "Selected words", "Selected words"],
    ["cover", paragraph, "![[https://example.org/cover.jpg]]"],
    ["empty properties", paragraph + "<p>Highlights:</p><hr><p>From the article.</p>", "Highlights:"],
    ["no article", "", ""],
    ["long article", paragraph.repeat(3000) + "<p>End of the garden.</p>", "End of the garden."],
]
for (const [name, body, marker, selection = ""] of fixtures) {
    const { window, document } = parseHTML(`<html><head><title>Seeds</title>
        ${name === "empty properties" ? "" : '<meta name="author" content="Camille"><meta name="description" content="From seed to plant">'}
        ${name === "cover" ? '<meta property="og:image" content="https://example.org/cover.jpg">' : ""}
        </head><body>${body ? "<article>" + body + "</article>" : ""}</body></html>`)
    document.URL = "https://example.org/garden/seeds"
    window.getSelection = () => selection
    const globals = {
        document, window, DOMParser, URL, TextEncoder, TextDecoder, setTimeout, clearTimeout,
        Node: window.Node, HTMLElement: window.HTMLElement, Element: window.Element, location: new URL(document.URL),
        Date: class extends Date { constructor() { super("2026-01-02T03:04:05Z") } },
    }
    const desktop = vm.runInNewContext(output[0].code + ";Desktop", { ...globals })
    const expected = await desktop.save(selection)
    const api = vm.runInNewContext(mobile + ";ExtensionPreprocessingJS", { ...globals })
    const result = await new Promise(completionFunction => api.run({ completionFunction }))
    assert.equal(result.url, document.URL)
    if (!body) {
        assert.equal(expected.raw.trim(), "")
        assert.equal(result.content, undefined)
    } else {
        assert.equal(result.title, expected.name)
        assert.deepEqual({ ...result.properties }, { ...expected.properties })
        const cover = expected.properties.image ? `![[${expected.properties.image}]]` : ""
        assert.equal(result.content, [cover, selection, expected.raw].filter(Boolean).join("\n\n"))
        assert.ok(expected.content.endsWith(expected.raw))
        if (name === "empty properties") {
            for (const key of ["author", "description", "image"]) assert.equal(result.properties[key], "")
        }
        assert.ok(result.content.includes(marker), name)
        if (name === "links and images") assert.ok(result.content.includes("https://example.org/bed.png"))
    }
    if (name === "no article") {
        document.body.innerHTML = '<form>Sign in to continue<input type="password"></form>'
        assert.equal((await api.capture()).content, undefined)
    }
    console.log("PASS", name, expected.raw.length)
}
