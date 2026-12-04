import SwiftUI
import UIKit

// The generic renderer of the core's shortcut table (capability `Shortcuts`): its keys in UIKit's
// and SwiftUI's terms, the window's key commands and the menu that lists them. ⌘ is the core's
// primary modifier. The window's live shortcuts come in `ShellView.shortcuts`; a focused control
// takes its scope's keys from `Keys.scope`.

enum Keys {
  static let table: [Shortcut] = shortcuts(locale: Locale.current.identifier(.bcp47))

  static func scope(_ scope: ShortcutScope) -> [Shortcut] { table.filter { $0.scope == scope } }
}

extension Shortcut {
  /// The key, as `UIKeyCommand` names it.
  var input: String {
    switch key {
    case .character(let character): character
    case .escape: UIKeyCommand.inputEscape
    case .`return`: "\r"
    case .up: UIKeyCommand.inputUpArrow
    case .down: UIKeyCommand.inputDownArrow
    case .left: UIKeyCommand.inputLeftArrow
    case .right: UIKeyCommand.inputRightArrow
    }
  }

  var flags: UIKeyModifierFlags {
    var flags: UIKeyModifierFlags = []
    if primary { flags.insert(.command) }
    if shift { flags.insert(.shift) }
    if alt { flags.insert(.alternate) }
    return flags
  }

  /// The key, as a SwiftUI keyboard shortcut names it.
  var keyEquivalent: KeyEquivalent {
    switch key {
    case .character(let character): KeyEquivalent(character.first ?? " ")
    case .escape: .escape
    case .`return`: .return
    case .up: .upArrow
    case .down: .downArrow
    case .left: .leftArrow
    case .right: .rightArrow
    }
  }

  var modifiers: EventModifiers {
    var modifiers: EventModifiers = []
    if primary { modifiers.insert(.command) }
    if shift { modifiers.insert(.shift) }
    if alt { modifiers.insert(.option) }
    return modifiers
  }
}

extension Shortcut {
  /// The window's key command for this shortcut: `action` gets it with its index in `Keys.table`.
  func keyCommand(action: Selector) -> UIKeyCommand {
    let command = UIKeyCommand(
      action: action, input: input, modifierFlags: flags,
      propertyList: Keys.table.firstIndex(of: self) ?? -1)
    command.discoverabilityTitle = label
    command.wantsPriorityOverSystemBehavior = true
    return command
  }
}

extension UIMenu {
  /// The menu the system lists the shortcuts in, after Edit.
  static func shortcuts(_ children: [UIMenuElement]) -> UIMenu {
    UIMenu(title: Words.shell.shortcutsTitle, children: children)
  }
}
