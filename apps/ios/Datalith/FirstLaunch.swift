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
                // The primary button. Opening a folder arrives with the vault slice.
                Button {} label: { PrimaryLabel(key: .openFolder, colors: colors) }
                    .buttonStyle(.borderedProminent)
                    .disabled(true)
                Button { perform(.openDocumentation) } label: {
                    Text(text(key: .openDocumentation)).fontWeight(.semibold).frame(maxWidth: .infinity)
                }
                .buttonStyle(SecondaryButtonStyle(colors: colors))
                .accessibilityIdentifier(String(describing: Function.openDocumentation))
            }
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

/// The label of the design system's primary Button: semibold, in `text-on-accent`, or in the
/// system's disabled look.
private struct PrimaryLabel: View {
    let key: TextKey
    let colors: Palette
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        let label = Text(text(key: key)).fontWeight(.semibold).frame(maxWidth: .infinity)
        if isEnabled {
            label.foregroundStyle(Color(rgba: colors.textOnAccent))
        } else {
            label
        }
    }
}

/// The design system's secondary Button: `surface-sunken` (`pressed` while held), a `border`
/// outline and a `text` label, in the system's capsule and at least `row-ios` high.
private struct SecondaryButtonStyle: ButtonStyle {
    let colors: Palette

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(Color(rgba: colors.text))
            .frame(maxWidth: .infinity, minHeight: Tokens.rowIos)
            .background(
                Capsule().fill(Color(rgba: configuration.isPressed ? colors.pressed : colors.surfaceSunken))
            )
            .overlay(Capsule().strokeBorder(Color(rgba: colors.border), lineWidth: Tokens.borderWidth))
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
