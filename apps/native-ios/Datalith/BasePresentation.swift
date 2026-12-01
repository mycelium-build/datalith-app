import SwiftUI

final class BaseMetrics: BaseTextMetrics {
  let font: UIFont
  init(_ font: UIFont) { self.font = font }
  func widestLine(lines: [String]) -> Float {
    Float(
      lines.reduce(CGFloat.zero) {
        max($0, ($1 as NSString).size(withAttributes: [.font: font]).width)
      })
  }
}

struct BaseCellID: Hashable {
  let path: String
  let property: String
}

@Observable @MainActor
final class BasePresentation {
  var views: [BaseViewInfo] = []
  var selected: String?
  var state: BaseState = baseLoadingState()
  var picker = false
  var rowPath: String?
  var cell: BaseCellID?
  var draft = ""
  var validation: String?
  var saving = false
  var revision = 0

  var hasError: Bool {
    switch state {
    case .definitionError, .queryError: true
    default: false
    }
  }

  func select(_ name: String) {
    guard selected != name else { return }
    selected = name
    state = baseLoadingState()
  }

  func cycle(_ step: Int) {
    guard !views.isEmpty, let index = views.firstIndex(where: { $0.name == selected }), cell == nil
    else { return }
    select(views[(index + step + views.count) % views.count].name)
  }

  func cancel() {
    guard !saving else { return }
    cell = nil
    validation = nil
  }

  func start(row: BaseViewRow, column: BaseColumn, value: BaseCell) {
    guard value.editable, cell == nil else { return }
    cell = BaseCellID(path: row.path, property: column.source)
    draft = value.kind == .boolean ? String(value.display != "true") : value.display
    validation = nil
  }

  func commit(model: AppModel) async {
    guard let cell, !saving, let service = model.service, let path = model.path, let selected else {
      return
    }
    saving = true
    defer { saving = false }
    do {
      try await service.editBase(path, view: selected, cell: cell, text: draft)
      self.cell = nil
      validation = nil
      revision += 1
    } catch { validation = fileMessage(error) }
  }
}
