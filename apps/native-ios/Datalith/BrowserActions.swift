import SwiftUI

extension String {
  var parentKey: String { split(separator: "/").dropLast().joined(separator: "/") }
  var filename: String { (self as NSString).lastPathComponent }
}

