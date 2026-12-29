import SwiftUI

struct BaseGraph: View {
  let graph: MobileGraph
  let fit: Int
  @Binding var finding: Bool
  let open: (String) -> Void
  @State private var model: GraphModel
  @State private var query = ""
  @State private var selection = GraphSelection.all
  @State private var destination: UInt32?

  init(graph: MobileGraph, fit: Int, finding: Binding<Bool>, open: @escaping (String) -> Void) {
    self.graph = graph
    self.fit = fit
    _finding = finding
    self.open = open
    _model = State(initialValue: graph.model())
  }

  var body: some View {
    let matches = matches()
    GraphInput(graph: graph, model: model, fit: fit, destination: destination,
      selection: matches.map { .matches(Set($0)) } ?? selection, select: { selection = $0 }, open: open)
      .ignoresSafeArea(.container, edges: .bottom)
      .overlay(alignment: .topLeading) {
        VStack(alignment: .leading, spacing: Tokens.fib8) {
          ForEach(model.legend.indices, id: \.self) { i in
            let item = model.legend[i]
            let group = GraphSelection.group(UInt32(i))
            Button { selection = selection == group ? .all : group } label: {
              HStack {
                Circle().fill(Color(graphColor(item.color, Colors.graphNode))).frame(width: 10, height: 10)
                Text(item.name).textStyle(.uiSecondary).foregroundStyle(Colors.textMuted)
              }.frame(minHeight: 32).contentShape(Rectangle())
            }
            .buttonStyle(TouchStyle())
            .opacity(selection == group || !selection.isGroup ? 1 : Tokens.opacityDisabled)
            .accessibilityAddTraits(selection == group ? .isSelected : [])
          }
        }
        .padding(.horizontal, Tokens.marginIos)
        .opacity(finding ? 0 : 1)
      }
      .overlay(alignment: .bottom) {
        if finding {
          VStack {
            ScrollView(.horizontal) {
              HStack {
                if matches?.isEmpty == true { Text("No Notes Found").textStyle(.uiSecondary) }
                ForEach((matches ?? []).prefix(6), id: \.self) { i in
                  Button(model.nodes[Int(i)].label) {
                    selection = .node(i)
                    destination = i
                    finding = false
                  }.buttonStyle(.glass)
                }
              }
            }.scrollIndicators(.hidden)
            FindInView(query: $query) { finding = false }
          }.padding(Tokens.fib13)
        }
      }
      .onChange(of: fit) { destination = nil; selection = .all }
      .onChange(of: finding) {
        if finding { destination = nil; selection = .all; query = "" }
      }
  }

  private func matches() -> [UInt32]? {
    let name = query.trimmingCharacters(in: .whitespacesAndNewlines)
    guard finding, !name.isEmpty else { return nil }
    return model.nodes.indices.filter { model.nodes[$0].label.localizedStandardContains(name) }.map(UInt32.init)
  }
}
