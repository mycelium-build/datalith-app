import Foundation

/// A catalog event can arrive via a directory watch, but an atomic save replaces the
/// vnode for the open file. Reattach to the replacement before watching for more edits.
final class DocumentObservation: @unchecked Sendable {
  private let file: URL
  private let changed: @Sendable () -> Void
  private let queue = DispatchQueue(label: "build.mycelium.datalith.document-observer")
  private var fileWatch: DispatchSourceFileSystemObject?
  private var folderWatch: DispatchSourceFileSystemObject?
  private var inode: NSNumber?

  init(file: URL, changed: @escaping @Sendable () -> Void) {
    self.file = file
    self.changed = changed
    queue.sync {
      folderWatch = watch(file.deletingLastPathComponent(), events: [.write, .rename]) {
        [weak self] in
        self?.attachIfReplaced()
      }
      attachIfReplaced(notify: false)
    }
  }

  deinit {
    fileWatch?.cancel()
    folderWatch?.cancel()
  }

  private func attachIfReplaced(notify: Bool = true) {
    let attributes = try? FileManager.default.attributesOfItem(atPath: file.path)
    let current = attributes?[.systemFileNumber] as? NSNumber
    guard current != inode else { return }
    inode = current
    fileWatch?.cancel()
    fileWatch = watch(file, events: [.write, .extend, .rename, .delete]) { [weak self] in
      guard let self else { return }
      attachIfReplaced(notify: false)
      changed()
    }
    if notify { changed() }
  }

  private func watch(
    _ url: URL, events: DispatchSource.FileSystemEvent,
    change: @escaping @Sendable () -> Void
  ) -> DispatchSourceFileSystemObject? {
    let descriptor = Darwin.open(url.path, O_EVTONLY | O_CLOEXEC)
    guard descriptor >= 0 else { return nil }
    let source = DispatchSource.makeFileSystemObjectSource(
      fileDescriptor: descriptor, eventMask: events, queue: queue)
    source.setEventHandler(handler: change)
    source.setCancelHandler { Darwin.close(descriptor) }
    source.resume()
    return source
  }
}
