import SwiftUI

@main
struct DatalithApp: App {
    init() {
        start(dataDir: URL.applicationSupportDirectory.path(percentEncoded: false))
    }

    var body: some Scene {
        WindowGroup {
            FirstLaunch()
        }
    }
}
