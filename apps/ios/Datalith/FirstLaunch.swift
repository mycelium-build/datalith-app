import SwiftUI

/// The first launch: open a folder as a vault, or the documentation.
struct FirstLaunch: View {
    @Environment(\.colorScheme) private var colorScheme
    @State private var note: Note?

    var body: some View {
        let colors = palette(dark: colorScheme == .dark)
        NavigationStack {
            VStack(spacing: Space.m) {
                Spacer()
                Text(text(key: .appName))
                    .font(.largeTitle.bold())
                    .foregroundStyle(Color(rgba: colors.foreground))
                Spacer()
                // Opening a folder arrives with the vault slice.
                Button {} label: { label(.openFolder, colors) }
                    .disabled(true)
                Button { perform(.openDocumentation) } label: { label(.openDocumentation, colors) }
                    .accessibilityIdentifier(String(describing: Function.openDocumentation))
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .tint(Color(rgba: colors.primaryBackground))
            .padding(Space.l)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(rgba: colors.background))
            .navigationDestination(item: $note) { NoteView(note: $0) }
        }
    }

    private func label(_ key: TextKey, _ colors: Palette) -> some View {
        Text(text(key: key))
            .foregroundStyle(Color(rgba: colors.primaryForeground))
            .frame(maxWidth: .infinity)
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
                .foregroundStyle(Color(rgba: colors.foreground))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(Space.m)
        }
        .background(Color(rgba: colors.background))
        .navigationTitle(note.vault)
    }
}
