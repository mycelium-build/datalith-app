import SwiftUI

struct TaskOptions {
  var filter = TextKey.all
  var priority = ""
  var sort = TextKey.fileOrder
  var reverse = false
  var query = ""
  var search = false
}

struct TaskMenus: View {
  @Binding var options: TaskOptions
  var body: some View {
    Menu {
      Button(text(key: .search)) {
        options.search.toggle()
        options.query = ""
      }
      ForEach([TextKey.all, .incomplete, .completed], id: \.self) { key in
        Button(text(key: key)) { options.filter = key }
      }
      ForEach(["A", "B", "C", "D", "E"], id: \.self) { letter in
        Button(text(key: .priority) + " " + letter) {
          options.filter = .priority
          options.priority = letter
        }
      }
    } label: {
      Pixel("funnel")
    }.accessibilityLabel(text(key: .filter))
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
      Pixel("arrow-down-a-z")
    }.accessibilityLabel(text(key: .sort))
  }
}

struct Checklist: View {
  @Environment(Vault.self) var vault
  @Environment(Typography.self) var fonts
  @Environment(\.colors) var colors
  @Binding var options: TaskOptions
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
    Text(list.progress).font(fonts.interface.font(14)).foregroundStyle(.secondary).padding(
      .horizontal, Tokens.space6)
    if options.search { TextField(text(key: .search), text: $options.query).padding(Tokens.space4) }
    if list.rows.isEmpty { Text(text(key: .noTasks)).padding(Tokens.space6) }
    LazyVStack(spacing: 0) {
      ForEach(list.rows, id: \.line) { row in
        HStack(alignment: .top, spacing: Tokens.space2) {
          Button {
            let today = Date.now.formatted(Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
            vault.save(toggleTask(source: vault.source, line: row.line, today: today))
          } label: {
            ZStack {
              Rectangle().strokeBorder(.secondary, lineWidth: Tokens.borderWidth)
              if row.done {
                Rectangle().fill(.tint)
                Pixel("check", Tokens.iconSm).foregroundStyle(Color(rgba: colors.textOnAccent))
              }
            }.frame(width: Tokens.iconMd, height: Tokens.iconMd).frame(
              width: Tokens.rowIos, height: Tokens.rowIos)
          }.disabled(vault.readOnly).accessibilityLabel(row.description).accessibilityAddTraits(
            row.done ? .isSelected : [])
          Text(row.priority.isEmpty ? "" : "(\(row.priority))").font(
            fonts.interface.font(14, bold: true)
          )
          .foregroundStyle(Color(rgba: inks[row.priority] ?? colors.textLink)).frame(
            minWidth: Tokens.iconLg
          )
          .padding(.top, Tokens.space3)
          VStack(alignment: .leading, spacing: Tokens.space1) {
            Text(row.description).strikethrough(row.done).opacity(row.done ? Tokens.opacityDone : 1)
            if !row.tags.isEmpty {
              Text(row.tags).font(fonts.interface.font(14)).foregroundStyle(
                Color(rgba: colors.textLink))
            }
            if !row.date.isEmpty {
              Text(row.date).font(fonts.interface.font(14)).foregroundStyle(.secondary)
            }
          }.padding(.vertical, Tokens.space2)
          Spacer()
        }.padding(.leading, row.nested ? Tokens.space6 : Tokens.space1).padding(
          .trailing, Tokens.space4
        )
        .frame(minHeight: Tokens.rowIos)
        Divider()
      }
    }
  }
}
