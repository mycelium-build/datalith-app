import UIKit
import WebKit

/// Only URL-only shares need a second load. Safari supplies its live page directly.
@MainActor final class WebClipper: NSObject, WKNavigationDelegate {
  private var view: WKWebView?
  private var result: CheckedContinuation<IncomingShare?, Never>?
  private var timeout: Task<Void, Never>?

  func load(_ url: URL) async -> IncomingShare? {
    await withCheckedContinuation { continuation in
      result = continuation
      timeout = Task {
        try? await Task.sleep(for: .seconds(15))
        if !Task.isCancelled { finish(nil) }
      }
      NotificationCenter.default.addObserver(self, selector: #selector(memoryWarning),
        name: UIApplication.didReceiveMemoryWarningNotification, object: nil)
      let rules = """
        [{"trigger":{"url-filter":".*","resource-type":["image","media","font"]},"action":{"type":"block"}},
         {"trigger":{"url-filter":".*","load-type":["third-party"]},"action":{"type":"block"}}]
        """
      WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "Clip", encodedContentRuleList: rules) {
        [weak self] list, _ in
        guard let self, result != nil else { return }
        guard let list else { finish(nil); return }
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.userContentController.add(list)
        let web = WKWebView(frame: CGRect(x: 0, y: 0, width: 390, height: 844), configuration: configuration)
        web.navigationDelegate = self
        view = web
        web.load(URLRequest(url: url))
      }
    }
  }

  @objc private func memoryWarning() { finish(nil) }

  private func finish(_ clip: IncomingShare?) {
    timeout?.cancel()
    timeout = nil
    NotificationCenter.default.removeObserver(self)
    view?.navigationDelegate = nil
    view?.stopLoading()
    view = nil
    result?.resume(returning: clip)
    result = nil
  }

  func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse) async -> WKNavigationResponsePolicy {
    guard response.isForMainFrame else { return .cancel }
    guard let http = response.response as? HTTPURLResponse, (200..<300).contains(http.statusCode),
      ["text/html", "application/xhtml+xml"].contains(http.mimeType ?? ""),
      http.expectedContentLength <= 8_000_000
    else { finish(nil); return .cancel }
    return .allow
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    guard let file = Bundle.main.url(forResource: "PageMetadata", withExtension: "js"),
      let script = try? String(contentsOf: file, encoding: .utf8)
    else { finish(nil); return }
    webView.callAsyncJavaScript(script + "\nreturn await ExtensionPreprocessingJS.capture()",
      arguments: [:], in: nil, in: .defaultClient) { [weak self] response in
      guard let result = try? response.get() as? [String: Any],
        let clip = IncomingShare.processed(result, suggested: ""), case .captured = clip.page
      else { self?.finish(nil); return }
      self?.finish(clip)
    }
  }

  func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { finish(nil) }
  func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
    finish(nil)
  }
  func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { finish(nil) }
}
