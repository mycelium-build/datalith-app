import SwiftUI

struct SearchPanel: View {
  @Bindable var model: AppModel
  @State private var query = ""
  @State private var hits: [SearchHit] = []
  @State private var pending = false
  @FocusState private var focused: Bool
  @Environment(\.dynamicTypeSize) private var size

  private var trimmed: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
  private var hint: String {
    if trimmed.isEmpty { return "Start typing to search your vault" }
    if trimmed.utf8.count < 3 { return "Keep typing to search" }
    return pending ? "Searching…" : "No files match your query"
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 0) {
      HStack {
        HStack {
          Pixel("search").foregroundStyle(Theme.muted)
          TextField("Search", text: $query).focused($focused)
            .autocorrectionDisabled().textInputAutocapitalization(.never)
            .submitLabel(.search).onSubmit { focused = false }
            .accessibilityLabel("Search vault").accessibilityIdentifier("searchField")
        }.padding(.horizontal, 12).frame(minHeight: 44)
          .background(Theme.panel, in: RoundedRectangle(cornerRadius: 9))
        Button {
          model.searching = false
        } label: {
          if size.isAccessibilitySize {
            Pixel("close").frame(width: 44, height: 44)
          } else {
            Text("Cancel")
          }
        }.accessibilityLabel("Cancel")
          .frame(minHeight: 44).accessibilityIdentifier("cancelSearch")
      }.padding(.horizontal, 14).padding(.vertical, 8)
      Divider()
      ScrollView {
        LazyVStack(alignment: .leading, spacing: 0) {
          if hits.isEmpty { Text(hint).foregroundStyle(Theme.muted).padding() }
          ForEach(hits, id: \.path) { hit in
            Button {
              Task { await model.navigate(hit.path, via: .replace) }
            } label: {
              VStack(alignment: .leading, spacing: 4) {
                let layout =
                  size.isAccessibilitySize
                  ? AnyLayout(VStackLayout(alignment: .leading))
                  : AnyLayout(HStackLayout(alignment: .firstTextBaseline))
                layout {
                  Text(hit.name).fontWeight(.semibold)
                  if !size.isAccessibilitySize { Spacer() }
                  let best = hits.first?.score ?? 0
                  let ratio = best > 0 ? hit.score / best : 0
                  let color = Color(
                    uiColor: Theme.ui(
                      ratio >= 0.66 ? "base.green" : ratio >= 0.33 ? "base.yellow" : "info",
                      fallback: .systemBlue))
                  Text(verbatim: String(format: "%.2f", hit.score))
                    .font(.caption.monospacedDigit()).foregroundStyle(color)
                    .padding(.horizontal, 5).padding(.vertical, 2)
                    .background(color.opacity(0.14), in: RoundedRectangle(cornerRadius: 4))
                }
                if !hit.folder.isEmpty {
                  Text(hit.folder + "/").font(.caption).foregroundStyle(Theme.muted)
                }
                if !hit.snippet.isEmpty {
                  Text(snippet(hit)).font(.subheadline).foregroundStyle(Theme.muted)
                    .lineLimit(size.isAccessibilitySize ? nil : 3)
                }
              }.multilineTextAlignment(.leading).padding(.horizontal, 16).padding(.vertical, 10)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(
                  Rectangle())
            }.buttonStyle(.plain).accessibilityIdentifier("result." + hit.path)
            Divider().padding(.leading, 16)
          }
        }
      }
    }
    .task { focused = true }
    .task(id: SearchRequest(query: trimmed, revision: model.catalogRevision)) {
      hits = []
      guard trimmed.utf8.count >= 3, let service = model.service else {
        pending = false
        return
      }
      pending = true
      do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
      let found = await service.search(trimmed)
      guard !Task.isCancelled else { return }
      hits = found
      pending = false
    }
  }

  private struct SearchRequest: Equatable {
    let query: String
    let revision: Int
  }

  private func snippet(_ hit: SearchHit) -> AttributedString {
    let result = NSMutableAttributedString(string: hit.snippet)
    for highlight in hit.highlights {
      let r = NSRange(location: Int(highlight.location), length: Int(highlight.length))
      if NSMaxRange(r) <= result.length {
        result.addAttribute(
          .backgroundColor, value: UIColor.systemYellow.withAlphaComponent(0.35), range: r)
        result.addAttribute(
          .font, value: UIFont.preferredFont(forTextStyle: .subheadline).withTraits(.traitBold),
          range: r)
      }
    }
    return (try? AttributedString(result, including: \.uiKit)) ?? AttributedString(hit.snippet)
  }
}
