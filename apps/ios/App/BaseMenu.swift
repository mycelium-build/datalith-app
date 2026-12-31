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

struct BaseMenu: View {
  let data: BaseSnapshot
  @Binding var options: BaseOptions
  let find: () -> Void
  let yaml: () -> Void
  let writable: Bool
  let popover: Bool
  @State private var showing = false
  @State private var editAfterDismiss = false

  var body: some View {
    if data.graph != nil {
      Menu {
        Button("Find a Note", action: find)
        if writable { Button("Edit the YAML File", action: yaml) }
      } label: { label }
    } else {
      Button { showing = true } label: { label }
        .popover(isPresented: $showing) {
          optionsForm
            .frame(idealWidth: 364, idealHeight: 420, maxHeight: popover ? 420 : nil)
            .presentationCompactAdaptation(popover ? .popover : .sheet)
            .presentationDetents([.height(420)])
            .presentationDragIndicator(popover ? .automatic : .visible)
            .presentationBackground(Colors.surface)
            .onChange(of: options) { Feedback.select() }
            .onDisappear {
              if editAfterDismiss { editAfterDismiss = false; yaml() }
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
    NavigationStack {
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
          NavigationLink("Columns") { columns }
        }
        Section("Filter") {
          ForEach(filters, id: \.column) { filter in
            NavigationLink {
              filter.navigationTitle(filter.name)
            } label: {
              LabeledContent(filter.name) {
                let value = filter.selected
                Text(value.map { $0.isEmpty ? "Empty" : $0 } ?? "All")
                  .lineLimit(2).foregroundStyle(value == nil ? Colors.textMuted : Colors.textSelected)
              }
            }
          }
        }
        if writable {
          Section {
            Button("Edit the YAML File") { editAfterDismiss = true; showing = false }
          }
        }
      }
      .scrollContentBackground(.hidden)
      .background(Colors.surface)
      .listSectionSpacing(.compact)
      .contentMargins(.top, Tokens.fib8, for: .scrollContent)
      .navigationTitle("View Options")
      .navigationBarTitleDisplayMode(.inline)
      .sheetClose()
      .toolbar {
        ToolbarItem(placement: .topBarTrailing) {
          Button("Reset") { options = BaseOptions(query: options.query) }.disabled(!options.active)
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
