import SwiftUI

@main
struct DatalithApp: App {
    private let preferences: Preferences

    init() {
        start(dataDir: URL.applicationSupportDirectory.path(percentEncoded: false))
        preferences = Preferences()
    }

    var body: some Scene {
        WindowGroup {
            FirstLaunch(preferences: preferences)
        }
    }
}
