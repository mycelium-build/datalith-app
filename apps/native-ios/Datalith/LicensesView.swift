import SwiftUI
import UIKit

/// The licences, Datalith's first; one opens its full text.
struct LicenceRows: View {
  let licences: [LicenceRow]
  @State private var open: LicenceRow?

  var body: some View {
    VStack(spacing: 0) {
    ForEach(Array(licences.enumerated()), id: \.element.key) { index, licence in
      Button { open = licence } label: {
        HStack {
          Text(licence.title).foregroundStyle(Theme.ink)
          Spacer(minLength: 8)
          Pixel(IconId.chevronRight.assetName).foregroundStyle(Theme.muted)
        }.frame(minHeight: 44).contentShape(Rectangle())
      }.buttonStyle(.plain)
        .accessibilityLabel(licence.title)
        .accessibilityIdentifier("licence.\(index)")
    }
    }
    .sheet(item: $open) { licence in
      NavigationStack {
        ScrollView {
        Text(verbatim: Core.shared.app.licenceText(key: licence.key)).themeFont(.code, .footnote, face: .mono)
          .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding()
        }.background(Theme.canvas).navigationTitle(licence.title).navigationBarTitleDisplayMode(.inline)
      }.themedSheet()
    }
  }
}

extension LicenceRow: Identifiable {
  public var id: String { key }
}
