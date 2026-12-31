import SwiftUI

struct BaseViewMenu: View {
  let views: [BaseViewName]
  let current: BaseViewName
  let select: (String) -> Void

  var body: some View {
    Menu {
      ForEach(views, id: \.name) { view in
        Button {
          if view.name != current.name { select(view.name) }
        } label: {
          Label { Text(view.name) } icon: {
            if view.name == current.name { Icon.check.image() }
            else { view.kind.icon.image() }
          }
        }
      }
    } label: {
      HStack(spacing: Tokens.fib8) {
        PixelIcon(current.kind.icon, size: Tokens.iconSm)
        Text(current.name).textStyle(.ui)
        PixelIcon(.chevronDown, size: Tokens.iconSm)
      }
      .frame(minHeight: Tokens.rowIos)
      .foregroundStyle(Colors.textMuted)
    }
  }
}

struct BaseMenuPresentation {
  enum Page: Hashable { case columns, filter(Int) }

  var path: [Page] = []
  var showing = false {
    didSet { if !showing { path = [] } }
  }
  var editAfterDismiss = false

  mutating func dismissed() -> Bool {
    showing = false
    defer { editAfterDismiss = false }
    return editAfterDismiss
  }
}

struct BaseMenu: View {
  @Environment(\.colorScheme) private var scheme
  let data: BaseSnapshot
  @Binding var options: BaseOptions
  @Binding var menu: BaseMenuPresentation
  let find: () -> Void
  let yaml: () -> Void
  let writable: Bool
  let popover: Bool
  private var card: Color? { scheme == .light ? Colors.surfaceControl : nil }

  var body: some View {
    if data.graph != nil {
      Menu {
        Button("Find a Note", action: find)
        if writable { Button("Edit the YAML File", action: yaml) }
      } label: { label }
    } else {
      Button { menu.showing = true } label: { label }
        .popover(isPresented: $menu.showing) {
          optionsForm
            .frame(idealWidth: 364, idealHeight: 420, maxHeight: popover ? 420 : nil)
            .presentationCompactAdaptation(popover ? .popover : .sheet)
            .presentationDetents([.height(420)])
            .presentationDragIndicator(popover ? .automatic : .visible)
            .presentationBackground(Colors.surface)
            .onChange(of: options) { Feedback.select() }
            .onDisappear {
              if menu.dismissed() { yaml() }
            }
        }
    }
  }

  private var label: some View { FilterLabel(title: "View Options", active: options.active) }

  var filters: [BaseFilterValues] {
    data.info.columns.indices.map { index in
      BaseFilterValues(requestID: ObjectIdentifier(data.request), column: index, name: data.info.columns[index].label,
        selected: $options.filters[index]) { [request = data.request] in
          request.filterChoices(column: UInt32(index))
        }
    }
  }

  private var optionsForm: some View {
    NavigationStack(path: $menu.path) {
      Form {
        Section {
          Picker("Sort By", selection: Binding(get: { options.sort }, set: {
            options.sort = $0
            options.descending = false
          })) {
            Text("From File").tag(nil as Int?)
            columnChoices
          }
          if options.sort != nil {
            Picker("Direction", selection: $options.descending) {
              Text("Ascending").tag(false)
              Text("Descending").tag(true)
            }.pickerStyle(.segmented)
          }
          if data.view.kind != .kanban {
            Picker("Group By", selection: $options.group) {
              Text("From File").tag(nil as Int?)
              Text("None").tag(Optional(-1))
              columnChoices
            }
          }
          NavigationLink("Columns", value: BaseMenuPresentation.Page.columns)
        }
        .listRowBackground(card)
        Section("Filter") {
          ForEach(filters, id: \.column) { filter in
            NavigationLink(value: BaseMenuPresentation.Page.filter(filter.column)) {
              LabeledContent(filter.name) {
                let value = filter.selected
                Text(value.map { $0.isEmpty ? "Empty" : $0 } ?? "All")
                  .lineLimit(2).multilineTextAlignment(.trailing)
                  .foregroundStyle(value == nil ? Colors.textMuted : Colors.textSelected)
                  .fontWeight(value == nil ? .regular : .semibold)
              }
            }
            .listRowInsets(.horizontal, Tokens.marginIos)
          }
        }
        .listRowBackground(card)
        if writable {
          Section {
            Button("Edit the YAML File") { menu.editAfterDismiss = true; menu.showing = false }
          }
          .listRowBackground(card)
        }
      }
      .filterForm("View Options", active: options.active) { options = BaseOptions(query: options.query) }
      .navigationDestination(for: BaseMenuPresentation.Page.self) { page in
        switch page {
        case .columns: columns
        case .filter(let index):
          if let filter = filters.first(where: { $0.column == index }) {
            filter.navigationTitle(filter.name)
          }
        }
      }
    }
    .tint(.primary)
  }

  private var columnChoices: some View {
    ForEach(data.info.columns.indices, id: \.self) { index in
      Text(data.info.columns[index].label).tag(Optional(index))
    }
  }

  private var columns: some View {
    List(data.info.columns.indices, id: \.self) { index in
      Toggle(data.info.columns[index].label, isOn: Binding(get: {
        !options.hidden.contains(index)
      }, set: { visible in
        if visible { options.hidden.remove(index) } else { options.hidden.insert(index) }
      }))
      .disabled(index == data.first)
    }
    .listSectionSpacing(.compact)
    .navigationBarTitleDisplayMode(.inline)
    .navigationTitle("Columns")
    .horizontalSheetBar()
  }
}

struct BaseFilterValues: View {
  let requestID: ObjectIdentifier
  let column: Int
  let name: String
  @Binding var selected: String?
  let load: @Sendable () -> [String]
  @State private var values: [String]?
  @State private var query = ""

  var body: some View {
    List {
      Section { choice(nil) }
      if let values {
        ForEach(query.isEmpty ? values : values.filter { $0.localizedStandardContains(query) }, id: \.self) {
          choice($0)
        }
      } else {
        ProgressView()
      }
    }
    .horizontalSheetBar()
    .navigationBarTitleDisplayMode(.inline)
    .listSectionSpacing(.compact)
    .searchable(text: $query, prompt: "Filter Values")
    .task(id: requestID) {
      let choices = await Task.detached(operation: load).value
      if !Task.isCancelled { values = choices }
    }
  }

  private func choice(_ value: String?) -> some View {
    Button { selected = value } label: {
      HStack {
        PixelIcon(.check).opacity(selected == value ? 1 : 0).accessibilityHidden(true)
        Text(value.map { $0.isEmpty ? "Empty" : $0 } ?? "All").multilineTextAlignment(.leading)
      }
    }
    .accessibilityAddTraits(selected == value ? .isSelected : [])
  }
}
