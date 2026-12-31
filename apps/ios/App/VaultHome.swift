import SwiftUI

enum VaultChoice {
  case home, browse, documentation
  case recent(SavedFolder)
}

struct VaultHome: View {
  @Environment(\.closeAtEnd) private var closeAtEnd
  private static let columnWidth: CGFloat = 570
  let recent: [SavedFolder]
  let current: String?
  let pick: (VaultChoice) -> Void
  let forget: (SavedFolder) -> Void
  let notice: FileMessage?

  var body: some View {
    if current == nil {
      content
        .safeAreaBar(edge: .bottom, spacing: Tokens.fib13) {
          actions(height: Tokens.actionLg)
            .padding([.horizontal, .bottom], Tokens.marginIos)
            .frame(maxWidth: Self.columnWidth)
        }
    } else {
      NavigationStack {
        content
          .folderActionBar(spacing: Tokens.fib13, maxWidth: Self.columnWidth) { actions(height: $0) }
          .navigationTitle("Vaults")
          .navigationBarTitleDisplayMode(.inline)
          .sheetClose()
          .toolbar {
            ToolbarItem(placement: closeAtEnd ? .topBarLeading : .topBarTrailing) {
              Button("Home") { pick(.home) }.tint(Colors.text)
            }
          }
      }
      .presentationBackground(Colors.surface)
    }
  }

  private var content: some View {
    VStack(alignment: .leading, spacing: Tokens.fib13) {
      if current != nil {
        documentation
      } else {
        if recent.isEmpty { Spacer() }
        VStack(spacing: Tokens.fib21) {
          DatalithLogo()
          Text("Datalith").textStyle(.brandHero)
        }
        .frame(maxWidth: .infinity)
        .padding(.bottom, Tokens.fib13)
        .layoutPriority(1)
      }
      if recent.isEmpty {
        Spacer()
      } else {
        Text("Recents").textStyle(.uiSection)
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(recent) { item in
              row(item)
              Colors.hairline.frame(height: Tokens.borderWidth)
            }
          }
        }
      }
    }
    .padding(.horizontal, Tokens.marginIos)
    .padding(.top, Tokens.marginIos)
    .frame(maxWidth: Self.columnWidth)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .foregroundStyle(Colors.text)
    .background(Colors.surface.ignoresSafeArea())
  }

  private func actions(height: CGFloat) -> some View {
    VStack(spacing: Tokens.fib13) {
      notice
      FolderButton(title: "Open a Folder", height: height) { pick(.browse) }
      if current == nil { documentation.frame(maxWidth: .infinity) }
    }
    .foregroundStyle(Colors.text)
  }

  private var documentation: some View {
    Button { pick(.documentation) } label: {
      HStack(spacing: Tokens.fib13) {
        PixelIcon(.book, size: current == nil ? Tokens.iconMd : Tokens.iconLg)
        Text(current == nil ? "Open Documentation" : "Documentation")
        if current == OpenFolder.documentationID {
          Spacer(minLength: 0)
          PixelIcon(.check, size: Tokens.iconSm)
            .foregroundStyle(Colors.accent)
            .padding(.trailing, Tokens.rowIos + Tokens.fib8)
        }
      }
      .frame(minHeight: Tokens.rowIos)
      .contentShape(Rectangle())
    }
    .buttonStyle(TouchStyle())
  }

  private func row(_ item: SavedFolder) -> some View {
    HStack(spacing: Tokens.fib8) {
      Button { pick(.recent(item)) } label: {
        HStack(spacing: Tokens.fib13) {
          PixelIcon(.folder, size: Tokens.iconLg)
          VStack(alignment: .leading, spacing: Tokens.fib5) {
            Text(item.name).textStyle(.uiStrong)
            Text(item.cloud ? "iCloud Drive" : UIDevice.current.userInterfaceIdiom == .pad ? "On My iPad" : "On My iPhone")
              .textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
          }
          Spacer()
          if current == item.id {
            PixelIcon(.check, size: Tokens.iconSm).foregroundStyle(Colors.accent)
          }
        }
        .frame(minHeight: Tokens.rowRecent)
        .contentShape(Rectangle())
      }
      Button { forget(item) } label: {
        PixelIcon(.close, size: Tokens.iconSm)
          .frame(width: Tokens.rowIos, height: Tokens.rowIos)
          .contentShape(Rectangle())
      }
      .accessibilityLabel("Remove \(item.name) from Recents")
    }
    .buttonStyle(TouchStyle())
  }
}

struct FolderButton: View {
  let title: LocalizedStringKey
  var height = Tokens.actionLg
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      HStack(spacing: Tokens.fib8) {
        PixelIcon(.folder)
        Text(title).textStyle(.uiStrong)
      }
      .frame(maxWidth: .infinity, minHeight: height)
      .foregroundStyle(Colors.textOnAccent)
      .glassEffect(.regular.tint(Colors.accent).interactive(), in: .capsule)
      .contentShape(.capsule)
    }
    .buttonStyle(.plain)
  }
}
