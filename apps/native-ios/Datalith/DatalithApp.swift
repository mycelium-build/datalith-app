import SwiftUI
import UniformTypeIdentifiers

@main
struct DatalithApp: App {
  @State private var model = AppModel()
  @Environment(\.scenePhase) private var phase

  var body: some Scene {
    WindowGroup {
      Group {
        if model.service != nil {
          Shell(model: model)
        } else {
          VStack(spacing: 24) {
            Text("DATALITH").font(.custom("PixeloidSans-Bold", size: 30, relativeTo: .title))
              .accessibilityAddTraits(.isHeader)
            Button("Open a folder") { model.picker = true }
              .buttonStyle(.borderedProminent).controlSize(.large)
              .accessibilityIdentifier("openFolder")
          }.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
      }
      .foregroundStyle(Theme.ink).background(Theme.canvas).tint(Theme.accent)
      .fileImporter(isPresented: $model.picker, allowedContentTypes: [.folder]) { result in
        let replacing = model.replacingRecentID
        model.replacingRecentID = nil
        switch result {
        case .success(let url): Task { await model.open(url, savedID: replacing) }
        case .failure(let error):
          if (error as NSError).code != NSUserCancelledError {
            model.errorMessage = error.localizedDescription
          }
        }
      }
      .alert(
        "Datalith",
        isPresented: Binding(
          get: { model.errorMessage != nil },
          set: { if !$0 { model.errorMessage = nil } })
      ) {
        Button("OK") { model.errorMessage = nil }.accessibilityIdentifier("dismissError")
      } message: {
        Text(model.errorMessage ?? "")
      }
      .task { await model.restore() }
      .onChange(of: phase) { _, value in
        if value == .background {
          let token = UIApplication.shared.beginBackgroundTask(withName: "Save Datalith note")
          Task {
            await model.flush()
            if token != .invalid { UIApplication.shared.endBackgroundTask(token) }
          }
        }
      }
    }
    .commands {
      CommandGroup(after: .textEditing) {
        Button("Edit document") { model.beginEditing(at: model.caret) }
          .keyboardShortcut("e", modifiers: .command)
          .disabled(
            model.editing || model.drawer || model.searching || !model.hasText || !model.writable)
        Button("Search vault") { model.showSearch() }.keyboardShortcut("k", modifiers: .command)
          .disabled(model.editing || model.service == nil)
      }
    }
  }
}
