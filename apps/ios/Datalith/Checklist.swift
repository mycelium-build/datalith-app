import SwiftUI

struct TaskOptions: Equatable {
  var filter = TextKey.all
  var priority = ""
  var sort = TextKey.fileOrder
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
        Button(text(key: .search)) {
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
            [TextKey.fileOrder, .priority, .date, .description, .project, .context], id: \.self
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

struct Checklist: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Binding var options: TaskOptions
  @Environment(\.dynamicTypeSize) var typeSize
  @State private var changing: TaskRow?
  @State private var collapsed: Set<UInt64> = []
  @State private var haptic = 0
  private func parents(in rows: [TaskRow]) -> [UInt64: UInt64] {
    guard !options.active, options.sort == .fileOrder, !options.reverse else { return [:] }
    var parents: [UInt64: UInt64] = [:]
    var parent: UInt64?
    for row in rows {
      if row.nested { parents[row.line] = parent } else { parent = row.line }
    }
    return parents
  }

  private var inks: [String: UInt32] {
    [
      "A": colors.prioAInk, "B": colors.prioBInk, "C": colors.prioCInk, "D": colors.prioDInk,
      "E": colors.prioEInk,
    ]
  }
  var body: some View {
    let list = tasks(
      source: vault.source, filter: options.filter, priority: options.priority, sort: options.sort,
      reverse: options.reverse, query: options.query)
    let parents = parents(in: list.rows)
    let groups = Set(parents.values)
    let visible = list.rows.filter { row in
      guard let parent = parents[row.line] else { return true }
      return !collapsed.contains(parent)
    }
    Text(list.progress).font(fonts.interface.font(14)).foregroundStyle(.secondary).padding(
      .horizontal, Tokens.space6)
    if options.active {
      Text(text(key: .filtered) + options.label).foregroundStyle(Color(rgba: colors.accent))
        .padding(
          .horizontal, Tokens.space6)
    }
    if options.search {
      TextField(text(key: .search), text: $options.query).tint(Color(rgba: colors.accent)).padding(
        Tokens.space4)
    }
    if list.rows.isEmpty { Text(text(key: .noTasks)).padding(Tokens.space6) }
    LazyVStack(spacing: 0) {
      ForEach(visible, id: \.line) { row in
        HStack(alignment: .top, spacing: Tokens.space2) {
          Toggle(
            row.description,
            isOn: Binding(
              get: { row.done },
              set: { _ in
                let today = Date.now.formatted(
                  Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
                if vault.save(toggleTask(source: vault.source, line: row.line, today: today)) {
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
            Text(row.description).strikethrough(row.done).opacity(row.done ? Tokens.opacityDone : 1)
            if !row.tags.isEmpty {
              Text(row.tags).font(fonts.interface.font(14)).foregroundStyle(
                Color(rgba: colors.text))
            }
            if typeSize.isAccessibilitySize && !row.date.isEmpty {
              Text(row.date).font(fonts.interface.font(14)).foregroundStyle(.secondary)
            }
          }.padding(.vertical, Tokens.space2).frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .onTapGesture { if !vault.readOnly { changing = row } }
          if groups.contains(row.line) {
            let folded = collapsed.contains(row.line)
            Button {
              if folded { collapsed.remove(row.line) } else { collapsed.insert(row.line) }
            } label: {
              Pixel(folded ? "chevron-right" : "chevron-down", Tokens.iconSm)
                .frame(width: Tokens.rowIos, height: Tokens.rowIos).contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityLabel(text(key: folded ? .expand : .collapse))
          }
          if !typeSize.isAccessibilitySize && !row.date.isEmpty {
            Text(row.date).font(fonts.interface.font(14)).foregroundStyle(.secondary)
              .fixedSize().padding(.top, Tokens.space3)
          }
        }.padding(.leading, row.nested ? Tokens.space6 : Tokens.space1).padding(
          .trailing, Tokens.space4
        )
        .frame(minHeight: Tokens.rowIos)
        .overlay(alignment: .bottom) { Divider() }
      }
    }.scrollTargetLayout().sensoryFeedback(.selection, trigger: haptic)
      .sheet(item: $changing) { row in
        TaskEditor(
          line: row.line,
          value: vault.source.components(separatedBy: "\n")[Int(row.line)].trimmingCharacters(
            in: .whitespacesAndNewlines))
      }
  }
}

extension TaskRow: Identifiable {
  public var id: UInt64 { line }
}
