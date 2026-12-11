import SwiftUI

/// The first launch: open a folder as a vault, or the documentation.
struct FirstLaunch: View {
    @Environment(\.colorScheme) private var colorScheme
    @State private var note: Note?

    var body: some View {
        let colors = palette(dark: colorScheme == .dark)
        NavigationStack {
            VStack(spacing: Tokens.space4) {
                Spacer()
                Text(text(key: .appName))
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color(rgba: colors.text))
                Spacer()
                // Opening a folder arrives with the vault slice. Disabled, it keeps the system's look.
                Button {} label: { Text(text(key: .openFolder)).frame(maxWidth: .infinity) }
                    .disabled(true)
                Button { perform(.openDocumentation) } label: {
                    Text(text(key: .openDocumentation))
                        .fontWeight(.semibold)
                        .foregroundStyle(Color(rgba: colors.textOnAccent))
                        .frame(maxWidth: .infinity)
                }
                    .accessibilityIdentifier(String(describing: Function.openDocumentation))
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .tint(Color(rgba: colors.accent))
            .padding(Tokens.space4)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(rgba: colors.surface))
            .navigationDestination(item: $note) { NoteView(note: $0) }
        }
    }

    private func perform(_ function: Function) {
        switch function {
        case .openDocumentation:
            note = openDocumentation()
        }
    }
}

/// A note, as plain text until the reader arrives.
struct NoteView: View {
    let note: Note
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        let colors = palette(dark: colorScheme == .dark)
        ScrollView {
            Text(note.text)
                .foregroundStyle(Color(rgba: colors.text))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(Tokens.space4)
        }
        .background(Color(rgba: colors.surface))
        .navigationTitle(note.vault)
    }
}
