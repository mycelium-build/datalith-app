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

  var newCard = false
  var cardActions: String?
  var findNode = false
  var graph: GraphScene?
  private var graphDefinition: String?

  var hasSheet: Bool {
    picker || rowPath != nil || newCard || cardActions != nil || findNode
  }

  func install(_ result: BaseState, definition: String) {
    // A catalog refresh can briefly report indexing after a card write. Keep the
    // mounted board (and its focused creation sheet) until the fresh snapshot arrives.
    if case .loading = result, case .ready(let previous) = state,
      previous.view.name == selected,
      previous.view.kind == .kanban || previous.view.kind == .graph { return }
    if case .ready(let snapshot) = result, case .graph(let source) = snapshot.layout {
      let data = source.data()
      if graph?.data != data || definition != graphDefinition {
        graph = GraphScene(source: source, data: data)
        graphDefinition = definition
      }
    } else {
      graph = nil
      findNode = false
    }
    if case .ready(let board) = result, case .kanban = board.layout {
      if let cardActions, !board.rows.contains(where: { $0.path == cardActions }) {
        self.cardActions = nil
      }
    } else {
      cardActions = nil
      newCard = false
    }
    state = result
  }

  var canCreateCard: Bool {
    guard case .ready(let board) = state,
      case .kanban(_, _, _, _, let canCreate) = board.layout else { return false }
    return canCreate && !board.groups.isEmpty
  }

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
    graph = nil
    newCard = false
    cardActions = nil
    findNode = false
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
