import UIKit
import WebKit

/// Shows the app's screens, which come from the torrent engine running inside
/// this same app (see Engine), and hands them magnet links and .torrent files
/// opened elsewhere on the phone. The page gets no access to the phone: there
/// is no JavaScript bridge, and only the engine's own address can be opened.
final class MainViewController: UIViewController, WKNavigationDelegate {
    private static let maxMagnet = 8192
    private static let maxTorrent = 2 * 1024 * 1024

    private var web: WKWebView!
    private let starting = UIStackView()
    private let message = UILabel()

    private var port: Int?
    private var key = ""
    private var loads = 0
    private var pageReady = false
    /// Set while the engine is asked whether it can still be reached.
    private var check: String?
    private var waiting: Timer?
    private var background = UIBackgroundTaskIdentifier.invalid

    private var pendingMagnet: String?
    private var pendingTorrent: (name: String, data: String)?

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(named: "Canvas")
        setUpWeb()
        setUpStarting()
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(returned), name: UIApplication.willEnterForegroundNotification, object: nil)
        center.addObserver(self, selector: #selector(left), name: UIApplication.didEnterBackgroundNotification, object: nil)
        Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in self?.watchDownloads() }
        wait()
    }

    // MARK: - Reaching the engine

    /// The engine takes a moment to start, and to recover when the app comes back.
    private func wait() {
        waiting?.invalidate()
        let since = Date()
        waiting = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] timer in
            guard let self else { return timer.invalidate() }
            guard let ready = Engine.ready() else { return }
            if ready.error != nil {
                timer.invalidate()
                self.showError()
            } else if let port = ready.port, let key = ready.key, self.check == nil || ready.checked == self.check {
                timer.invalidate()
                self.check = nil
                self.connect(port: port, key: key)
            } else if Date().timeIntervalSince(since) > 30 {
                timer.invalidate()
                self.showError()
            }
        }
    }

    /// iOS can take the engine's connections away while the app isn't open, and
    /// another app could then answer at its address. So the key is only handed
    /// over after the engine itself has said that all is well.
    private func recheck() {
        let id = UUID().uuidString
        check = id
        Engine.check(id)
        wait()
    }

    private func connect(port: Int, key: String) {
        guard port != self.port || key != self.key || !pageReady else { return deliverPending() }
        self.port = port
        self.key = key
        pageReady = false
        // The number makes it a new address, so the page really is loaded again.
        loads += 1
        web.load(URLRequest(url: URL(string: "http://127.0.0.1:\(port)/?\(loads)#key=\(key)")!))
    }

    private func owns(_ url: URL?) -> Bool {
        guard let url, let port else { return false }
        return url.scheme == "http" && url.host == "127.0.0.1" && url.port == port && url.user == nil
    }

    // MARK: - In the background

    @objc private func returned() {
        endBackgroundTime()
        if port != nil { recheck() } else { wait() }
    }

    /// iOS pauses the app soon after it leaves the screen. This asks for the short
    /// extra time it offers, about half a minute, so small downloads can finish.
    @objc private func left() {
        guard background == .invalid, Engine.isDownloading else { return }
        background = UIApplication.shared.beginBackgroundTask { [weak self] in self?.endBackgroundTime() }
    }

    private func endBackgroundTime() {
        guard background != .invalid else { return }
        UIApplication.shared.endBackgroundTask(background)
        background = .invalid
    }

    private func watchDownloads() {
        let downloading = Engine.isDownloading
        // A locked phone stops downloading, so the screen stays on meanwhile.
        UIApplication.shared.isIdleTimerDisabled = downloading
        if !downloading { endBackgroundTime() }
    }

    // MARK: - Links and files from other apps

    /// Nothing is ever added by itself: the page shows it and you confirm.
    func take(_ url: URL) -> Bool {
        if url.scheme?.lowercased() == "magnet" {
            let magnet = url.absoluteString
            guard magnet.count <= Self.maxMagnet, magnet.lowercased().hasPrefix("magnet:?") else { return false }
            pendingMagnet = magnet
        } else if url.isFileURL {
            guard let data = readTorrent(url) else {
                say("That .torrent file couldn’t be opened.")
                return false
            }
            pendingTorrent = (url.lastPathComponent, data.base64EncodedString())
        } else {
            return false
        }
        deliverPending()
        return true
    }

    private func readTorrent(_ url: URL) -> Data? {
        let borrowed = url.startAccessingSecurityScopedResource()
        defer { if borrowed { url.stopAccessingSecurityScopedResource() } }
        guard let file = try? FileHandle(forReadingFrom: url), let data = try? file.read(upToCount: Self.maxTorrent + 1) else { return nil }
        try? file.close()
        // iOS puts copies of files opened from some apps here. They are no use afterwards.
        let folder = url.deletingLastPathComponent().resolvingSymlinksInPath()
        if folder == Engine.downloads.appendingPathComponent("Inbox").resolvingSymlinksInPath() { try? FileManager.default.removeItem(at: url) }
        return data.count <= Self.maxTorrent ? data : nil
    }

    private func deliverPending() {
        guard pageReady, check == nil, owns(web.url) else { return }
        if let magnet = pendingMagnet {
            pendingMagnet = nil
            run("location.hash = '#add=' + encodeURIComponent(magnet)", ["magnet": magnet])
        }
        if let torrent = pendingTorrent {
            pendingTorrent = nil
            run("dispatchEvent(new CustomEvent('electromagnet:torrent', { detail: { name, data } }))", ["name": torrent.name, "data": torrent.data])
        }
    }

    /// The values are passed separately, so they can't be mistaken for code.
    private func run(_ script: String, _ values: [String: Any]) {
        web.callAsyncJavaScript(script, arguments: values, in: nil, in: .page) { result in
            if case .failure(let error) = result { NSLog("page: %@", error.localizedDescription) }
        }
    }

    // MARK: - Web view

    private func setUpWeb() {
        let settings = WKWebViewConfiguration()
        settings.websiteDataStore = .nonPersistent()
        settings.allowsInlineMediaPlayback = true
        settings.applicationNameForUserAgent = "Mobile/15E148 ElectromagnetPhone" // the page leaves out what only makes sense on a computer
        web = WKWebView(frame: .zero, configuration: settings)
        web.navigationDelegate = self
        web.allowsLinkPreview = false
        web.isOpaque = false
        web.backgroundColor = UIColor(named: "Canvas")
        web.scrollView.backgroundColor = UIColor(named: "Canvas")
        web.scrollView.contentInsetAdjustmentBehavior = .never // the page keeps clear of the bottom edge itself
        web.isHidden = true
        #if DEBUG
        web.isInspectable = true
        #endif
        web.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(web)
        NSLayoutConstraint.activate([
            web.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            web.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor),
            web.bottomAnchor.constraint(equalTo: view.bottomAnchor)
        ])
    }

    private func setUpStarting() {
        let magnet = UIImageView(image: UIImage(named: "Magnet"))
        message.textColor = UIColor(named: "Ink")
        message.font = .preferredFont(forTextStyle: .body)
        message.adjustsFontForContentSizeCategory = true
        message.textAlignment = .center
        message.numberOfLines = 0
        starting.axis = .vertical
        starting.alignment = .center
        starting.spacing = 24
        starting.addArrangedSubview(magnet)
        starting.addArrangedSubview(message)
        starting.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(starting)
        NSLayoutConstraint.activate([
            magnet.widthAnchor.constraint(equalToConstant: 88),
            magnet.heightAnchor.constraint(equalToConstant: 88),
            starting.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            starting.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 32),
            starting.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -32)
        ])
    }

    private func showError() {
        pageReady = false
        web.isHidden = true
        starting.isHidden = false
        message.text = "ElectroMagnet couldn’t start. Close it and open it again."
        UIAccessibility.post(notification: .announcement, argument: message.text)
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let url = action.request.url
        if let url, url.scheme == "electromagnet-file", action.navigationType == .linkActivated, owns(action.sourceFrame.request.url) {
            openFile(url)
        }
        decisionHandler(owns(url) ? .allow : .cancel) // anything else is not opened
    }

    func webView(_ webView: WKWebView, decidePolicyFor response: WKNavigationResponse, decisionHandler: @escaping (WKNavigationResponsePolicy) -> Void) {
        decisionHandler(owns(response.response.url) && response.canShowMIMEType ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard owns(webView.url) else { return }
        pageReady = true
        web.isHidden = false
        starting.isHidden = true
        message.text = nil
        deliverPending()
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        NSLog("page didn't load: %@", error.localizedDescription)
        if !pageReady { showError() }
    }

    /// iOS closes the page to save memory now and then.
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        pageReady = false
        recheck()
    }

    // MARK: - Finished files

    /// Offers a finished file to the app you choose.
    private func openFile(_ link: URL) {
        let path = link.absoluteString.dropFirst("electromagnet-file:".count).removingPercentEncoding
        guard let path, let file = Engine.download(at: path) else {
            return say("That file couldn’t be opened. You’ll find your downloads in the Files app.")
        }
        let share = UIActivityViewController(activityItems: [file], applicationActivities: nil)
        share.popoverPresentationController?.sourceView = view
        present(share, animated: true)
    }

    private func say(_ text: String) {
        let alert = UIAlertController(title: nil, message: text, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        present(alert, animated: true)
    }
}
