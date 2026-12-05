import SwiftUI

// The registry of ReaderValue (architecture §12.7): how each kind of property value is drawn in
// the properties card of a note in reading. A new kind fails this build until it is drawn here.

/// One value of a property in the card (PropertyCard.swift). Two taps edit at its line when
/// `editable`; one tap follows a link.
struct ReaderValueView<Edits: Gesture>: View {
  let value: ReaderValue
  let font: UIFont
  let editable: Bool
  let edits: Edits
  let follow: () -> Void

  var body: some View {
    switch value {
    case .text(let text):
      Text(text).fixedSize(horizontal: false, vertical: true)
        .gesture(edits, isEnabled: editable)
    case .boolean(let checked):
      // A checkbox that cannot be changed in reading, as on the desktop.
      TaskCheckbox(checked: checked, size: font.pointSize)
        .accessibilityAddTraits(.isToggle)
        .accessibilityValue(String(checked ? 1 : 0))
        .gesture(edits, isEnabled: editable)
    case .link(let label):
      Text(label).foregroundStyle(Color(uiColor: Theme.link)).underline()
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        .gesture(edits, isEnabled: editable)
        // Declared after the two taps: one tap waits for them to fail.
        .onTapGesture(perform: follow)
        .accessibilityAddTraits(.isLink)
        .accessibilityAction { follow() }
    }
  }
}
