import SwiftUI

enum VaultChoice {
  case home, browse, documentation
  case recent(SavedFolder)
}

struct VaultHome: View {
  let recent: [SavedFolder]
  let current: String?
  let pick: (VaultChoice) -> Void
  let forget: (SavedFolder) -> Void
  let notice: FileMessage?

  var body: some View {
    if current == nil {
      content
    } else {
      NavigationStack {
        content
          .navigationTitle("Vaults")
          .navigationBarTitleDisplayMode(.inline)
          .sheetClose()
          .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
              Button("Home") { pick(.home) }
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
    .safeAreaBar(edge: .bottom, spacing: Tokens.fib13) {
      VStack(spacing: Tokens.fib13) {
        notice
        FolderButton(title: "Open a Folder") { pick(.browse) }
        if current == nil { documentation.frame(maxWidth: .infinity) }
      }
      .padding(.bottom, Tokens.marginIos)
    }
    .foregroundStyle(Colors.text)
    .padding(.horizontal, Tokens.marginIos)
    .padding(.top, Tokens.marginIos)
    .frame(maxWidth: 570)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Colors.surface.ignoresSafeArea())
  }

  private var documentation: some View {
    Button { pick(.documentation) } label: {
      HStack(spacing: Tokens.fib13) {
        PixelIcon(.book, size: current == nil ? Tokens.iconMd : Tokens.iconLg)
        Text(current == nil ? "Open Documentation" : "Documentation")
        if current == OpenFolder.documentationID { PixelIcon(.check).foregroundStyle(Colors.accent) }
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
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      HStack(spacing: Tokens.fib8) {
        PixelIcon(.folder)
        Text(title).textStyle(.uiStrong)
      }
      .frame(maxWidth: .infinity, minHeight: Tokens.actionLg)
      .foregroundStyle(Colors.textOnAccent)
      .glassEffect(.regular.tint(Colors.accent).interactive(), in: .capsule)
      .contentShape(.capsule)
    }
    .buttonStyle(.plain)
  }
}
