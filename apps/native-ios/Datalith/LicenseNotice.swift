import Foundation

struct LicenseNotice: Identifiable {
  let title: String
  let text: String
  var id: String { title }

  static let all: [Self] = {
    func bundled(_ filename: String) -> String {
      guard let url = Bundle.main.url(forResource: filename, withExtension: nil) else { return "" }
      return (try? String(contentsOf: url, encoding: .utf8)) ?? ""
    }
    return entries(mit: bundled("LICENSE"), overview: bundled("LICENSING.md"), notices: bundled("THIRD-PARTY-NOTICES.md"))
  }()

  static func entries(mit: String, overview: String, notices: String) -> [Self] {
    var entries = [Self(title: "MIT License (Datalith)", text: mit),
                   Self(title: "Licensing overview", text: overview)]
    // License bodies can contain Markdown headings themselves. Only the headings
    // outside a fenced block delimit notices in the generated inventory.
    var section = "", title = "", lines: [String] = [], fenced = false
    var assets: [(String, String, String)] = []
    var texts: [String: String] = [:]
    var packages: [String: [String]] = [:]
    func finish() {
      guard !title.isEmpty else { return }
      let metadata = lines.prefix { $0 != "```" }
      let body = lines.dropFirst(metadata.count + 1).prefix { $0 != "```" }.joined(separator: "\n")
      switch section {
      case "Bundled assets":
        let prefix = "- License text: "
        let path = metadata.first { $0.hasPrefix(prefix) }.map { String($0.dropFirst(prefix.count)) } ?? ""
        assets.append((title, metadata.joined(separator: "\n").trimmingCharacters(in: .newlines), path))
      case "Bundled asset license texts": texts[title] = body
      case "License texts":
        for line in metadata where line.hasPrefix("- `") {
          let fields = line.dropFirst(3).split(separator: "`", maxSplits: 1)
          guard fields.count == 2, let version = fields[1].split(separator: " ").first else { continue }
          let name = String(fields[0]) + " " + version
          packages[name, default: []].append("\(line.dropFirst(2))\n\n\(title)\n\n\(body)")
        }
      default: break
      }
    }
    for line in notices.components(separatedBy: "\n") {
      if !fenced, line.hasPrefix("# ") || line.hasPrefix("## ") || line.hasPrefix("### ") {
        finish()
        title = ""
        lines = []
        if line.hasPrefix("### ") { title = String(line.dropFirst(4)) }
        else { section = String(line.drop { $0 == "#" || $0 == " " }) }
      } else {
        lines.append(line)
        if line == "```" { fenced.toggle() }
      }
    }
    finish()
    entries += assets.map { Self(title: $0.0, text: $0.1 + "\n\n" + (texts[$0.2] ?? "")) }
    entries += packages.keys.sorted().map { Self(title: $0, text: packages[$0]!.joined(separator: "\n\n")) }
    return entries
  }
}
