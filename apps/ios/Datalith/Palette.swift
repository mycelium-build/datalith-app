import SwiftUI

extension Color {
    /// A colour of the core's palette, given as 0xRRGGBBAA.
    init(rgba: UInt32) {
        func channel(_ shift: UInt32) -> Double { Double(rgba >> shift & 0xFF) / 255 }
        self.init(.sRGB, red: channel(24), green: channel(16), blue: channel(8), opacity: channel(0))
    }
}
