import SwiftUI

struct TaskOptions: Equatable {
  static let sorts = [TextKey.priority, .date, .description, .project, .context]
  var filter = TextKey.all
  var priority = ""
  var sort = TextKey.date
  var reverse = false
  var query = ""
  var search = false
  var active: Bool { filter != .all || !query.isEmpty }
  var label: String {
    text(key: filter) + (filter == .priority ? " " + priority : "")
      + (query.isEmpty ? "" : " · " + query)
  }
}

struct TaskMenus: ToolbarContent {
  @Environment(\.colors) var colors
  @Binding var options: TaskOptions
  var body: some ToolbarContent {
    ToolbarItem(placement: .bottomBar) {
      Menu {
        Button(text(key: .searchList)) {
          options.search.toggle()
          options.query = ""
        }
        Picker(
          text(key: .filter),
          selection: Binding(
            get: { options.filter == .priority ? options.priority : text(key: options.filter) },
            set: { value in
              let basic = [TextKey.all, .incomplete, .completed].first { text(key: $0) == value }
              options.filter = basic ?? .priority
              options.priority = basic == nil ? value : ""
            })
        ) {
          ForEach([TextKey.all, .incomplete, .completed], id: \.self) { key in
            Text(text(key: key)).tag(text(key: key))
          }
          ForEach(["A", "B", "C", "D", "E"], id: \.self) { letter in
            Text(text(key: .priority) + " " + letter).tag(letter)
          }
        }
      } label: {
        commandLabel(.filter, "funnel")
      }.menuOrder(.fixed).tint(Color(rgba: options.active ? colors.accent : colors.text))
        .accessibilityValue(options.label)
    }
    ToolbarItem(placement: .bottomBar) {
      Menu {
        Picker(text(key: .sort), selection: $options.sort) {
          ForEach(
            TaskOptions.sorts, id: \.self
          ) { key in
            Text(text(key: key)).tag(key)
          }
        }
        Toggle(text(key: .reverse), isOn: $options.reverse)
      } label: {
        commandLabel(.sort, "arrow-down-a-z")
      }.menuOrder(.fixed).accessibilityValue(text(key: options.sort))
    }
  }
}

extension Vault {
  func tick(line: UInt64, rendered: String, success: @escaping () -> Void) {
    guard rendered.utf8.elementsEqual(source.utf8) else { return }
    let today = Date.now.formatted(
      Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
    save({ toggleTask(source: $0, line: line, today: today) }, success: success)
  }
}

struct Checklist: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Binding var options: TaskOptions
  @Environment(\.dynamicTypeSize) var typeSize
  @Binding var collapsed: Set<UInt64>
  @State private var haptic = 0
  @FocusState private var searching: Bool
  private static let lastIndentedLevel: UInt64 = 6

  private var inks: [String: UInt32] {
    [
      "A": colors.prioAInk, "B": colors.prioBInk, "C": colors.prioCInk, "D": colors.prioDInk,
      "E": colors.prioEInk,
    ]
  }
  @Binding var position: ScrollPosition
  @State private var result: (request: Request, list: TaskList)?
  private struct Request: Equatable {
    let path: String?
    let source: String
    let options: TaskOptions
    let collapsed: Set<UInt64>

    static func == (lhs: Self, rhs: Self) -> Bool {
      lhs.path == rhs.path && lhs.options == rhs.options && lhs.collapsed == rhs.collapsed
        && lhs.source.utf8.elementsEqual(rhs.source.utf8)
    }
  }

  var body: some View {
    let request = Request(
      path: vault.current?.path, source: vault.source, options: options,
      collapsed: options.active ? [] : collapsed)
    VStack(alignment: .leading, spacing: 0) {
      if let result { content(result.list, rendered: result.request) } else { ProgressView() }
    }
    .onChange(of: vault.source) { before, after in
      if before.utf8.count(where: { $0 == 10 }) != after.utf8.count(where: { $0 == 10 }) {
        collapsed = []
      }
    }
    .onChange(of: vault.current) { collapsed = [] }
    .task(id: request) {
      let list = await Task.detached {
        let options = request.options
        return tasksCollapsed(
          source: request.source, filter: options.filter, priority: options.priority,
          sort: options.sort, reverse: options.reverse, query: options.query,
          collapsed: Array(request.collapsed))
      }.value
      if !Task.isCancelled { result = (request, list) }
    }
  }

  private func highlighted(_ text: String) -> Text {
    guard let passage = vault.passage else { return Text(text) }
    return Text(passage.highlighted(AttributedString(text), color: colors.searchHighlight))
  }

  @ViewBuilder private func content(_ list: TaskList, rendered: Request) -> some View {
    Text(list.progress).font(fonts.interface.font(14)).foregroundStyle(.secondary).padding(
      .horizontal, Tokens.space6)
    if options.active {
      Text(text(key: .filtered) + options.label).foregroundStyle(Color(rgba: colors.accent))
        .padding(
          .horizontal, Tokens.space6)
    }
    if options.search {
      HStack {
        TextField(text(key: .searchList), text: $options.query)
          .focused($searching).submitLabel(.search).onAppear { searching = true }
          .textInputAutocapitalization(.never)
        Button {
          options.query = ""
          options.search = false
        } label: { commandLabel(.close, "close") }
      }.padding(Tokens.space4).tint(Color(rgba: colors.accent))
    }
    if !list.parseErrors.isEmpty {
      let lines = rendered.source.components(separatedBy: "\n")
      DisclosureGroup(text(key: .unreadableLines)) {
        ForEach(list.parseErrors, id: \.self) { line in
          if line < lines.count {
            Text(verbatim: "\(line + 1)  " + lines[Int(line)]).font(fonts.code.font(15))
              .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
          }
        }
      }.padding(Tokens.space4)
    }
    if list.rows.isEmpty { Text(text(key: options.active ? .noResults : .noTasks)).padding(Tokens.space6) }
    LazyVStack(spacing: 0) {
      ForEach(list.rows, id: \.line) { row in
        HStack(alignment: .top, spacing: Tokens.space2) {
          Toggle(
            row.description,
            isOn: Binding(
              get: { row.done },
              set: { _ in
                guard rendered.path == vault.current?.path else { return }
                vault.tick(line: row.line, rendered: rendered.source) {
                  haptic += 1
                }
              })
          ).toggleStyle(SquareToggle()).accessibilityLabel(row.description).disabled(vault.readOnly)
            .opacity(
              vault.readOnly ? Tokens.opacityDisabled : 1)
          if !row.priority.isEmpty || !row.done {
            Text(row.priority.isEmpty ? "" : "(\(row.priority))").font(
              fonts.interface.font(14, bold: true)
            )
            .foregroundStyle(Color(rgba: inks[row.priority] ?? colors.text)).frame(
              minWidth: Tokens.iconLg
            )
            .padding(.top, Tokens.space3)
          }
          VStack(alignment: .leading, spacing: Tokens.space1) {
            highlighted(row.description).strikethrough(row.done).opacity(row.done ? Tokens.opacityDone : 1)
            if !row.tags.isEmpty {
              highlighted(row.tags).font(fonts.interface.font(14)).foregroundStyle(
                Color(rgba: colors.text))
            }
            if typeSize.isAccessibilitySize && !row.date.isEmpty {
              highlighted(row.date).font(fonts.interface.font(14)).foregroundStyle(.secondary)
            }
          }.padding(.vertical, Tokens.space2).frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .onTapGesture {
              guard !vault.readOnly, vault.taskDraft == nil, rendered.path == vault.current?.path,
                rendered.source.utf8.elementsEqual(vault.source.utf8)
              else { return }
              let lines = vault.source.components(separatedBy: "\n")
              guard row.line < lines.count else { return }
              let original = lines[Int(row.line)].trimmingCharacters(in: .whitespacesAndNewlines)
              vault.prepareEditor {
                guard rendered.source.utf8.elementsEqual(vault.source.utf8) else { return }
                vault.beginTask(TaskDraft(line: row.line, original: original, value: original))
              }
            }
          if row.hasChildren && !options.active {
            let folded = collapsed.contains(row.line)
            Button {
              if folded { collapsed.remove(row.line) } else { collapsed.insert(row.line) }
            } label: {
              Pixel(folded ? "chevron-right" : "chevron-down", Tokens.iconSm)
                .frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityLabel(text(key: folded ? .expand : .collapse))
          }
          if !typeSize.isAccessibilitySize && !row.date.isEmpty {
            highlighted(row.date).font(fonts.interface.font(14)).foregroundStyle(.secondary)
              .fixedSize().padding(.top, Tokens.space3)
          }
        }
        .padding(.leading, Tokens.space1 + CGFloat(min(row.depth, Self.lastIndentedLevel)) * Tokens.space4)
        .padding(.trailing, Tokens.space4)
        .frame(minHeight: Tokens.rowIos)
        .modifier(ReadingRow(id: Int(row.line)))
        .id(row.line)
        .overlay(alignment: .bottom) { Divider() }
      }
    }.scrollTargetLayout()
      .modifier(
        PassageScroll(position: $position) {
          collapsed = []
          return list.rows.map { ($0.line, $0.description + " " + $0.tags + " " + $0.date) }
        }
      ).sensoryFeedback(.selection, trigger: haptic)
      .sheet(
        isPresented: Binding(
          get: { vault.taskEditing }, set: { if !$0 { vault.closeTask() } })
      ) {
        if let draft = vault.taskDraft, let line = draft.line {
          TaskEditor(line: line, original: draft.original)
        }
      }
  }
}

extension TaskRow: Identifiable {
  public var id: UInt64 { line }
}
