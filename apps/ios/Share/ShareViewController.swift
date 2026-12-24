import SwiftUI

final class ShareViewController: UIViewController {
  override func viewDidLoad() {
    super.viewDidLoad()
    guard let context = extensionContext, let directory = ShareVault.directory else {
      extensionContext?.cancelRequest(withError: VaultError.Unavailable)
      return
    }
    let providers = context.inputItems.compactMap { $0 as? NSExtensionItem }.flatMap { $0.attachments ?? [] }
    let host = UIHostingController(rootView: ShareNote(directory: directory, providers: providers) { saved in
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
