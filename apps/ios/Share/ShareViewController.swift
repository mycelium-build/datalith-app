import SwiftUI

final class ShareViewController: UIViewController {
  override func viewDidLoad() {
    super.viewDidLoad()
    guard let context = extensionContext, let directory = ShareVault.directory else {
      extensionContext?.cancelRequest(withError: VaultError.Unavailable)
      return
    }
    let items = context.inputItems.compactMap { $0 as? NSExtensionItem }
    let host = UIHostingController(rootView: ShareNote(
      directory: directory, providers: items.flatMap { $0.attachments ?? [] },
      itemText: items.compactMap { $0.attributedContentText?.string }
    ) { saved in
      if saved { context.completeRequest(returningItems: nil) }
      else { context.cancelRequest(withError: CocoaError(.userCancelled)) }
    })
    addChild(host)
    host.view.frame = view.bounds
    host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(host.view)
    host.didMove(toParent: self)
    preferredContentSize = host.sizeThatFits(in: view.bounds.size)
  }
}
