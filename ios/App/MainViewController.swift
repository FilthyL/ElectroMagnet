import UIKit
import WebKit

/// Shows the app's screens, which come from the torrent engine running inside
/// this same app (see Engine), and hands them magnet links and .torrent files
/// opened elsewhere on the phone. The page gets no access to the phone: there
/// is no JavaScript bridge, and only the engine's own address can be opened.
/// A few links of its own ask for something that only the app can do.
final class MainViewController: UIViewController {
    private static let maxMagnet = 8192
    private static let maxTorrent = 2 * 1024 * 1024

    private var web: WKWebView!
    private let starting = UIStackView()
    private let message = UILabel()

    private var port: Int?
    private var key = ""
    private var loads = 0
    private var pageReady = false
    /// While the engine is asked whether it can still be reached.
    private var checking = false
    private let background = Background()
    private var phone: Phone!

    private var pendingMagnet: String?
    private var pendingTorrent: (name: String, data: String)?
    private var saved: URL?

    override func viewDidLoad() {
        super.viewDidLoad()
        setUpWeb()
        paint()
        setUpStarting()
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(returned), name: UIApplication.willEnterForegroundNotification, object: nil)
        center.addObserver(self, selector: #selector(left), name: UIApplication.didEnterBackgroundNotification, object: nil)
        phone = Phone { [weak self] in self?.look() }
        background.woken = { [weak self] in self?.recheck() }
        checking = true
        Engine.start { [weak self] in self?.connect($0) }
        Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in self?.look() }
    }

    // MARK: - Reaching the engine

    /// iOS can take the engine's connections away while the app isn't open, and
    /// another app could then answer at its address. So the key is only handed
    /// over after the engine itself has said that all is well.
    private func recheck() {
        guard !checking else { return }
        checking = true
        Engine.check { [weak self] in self?.connect($0) }
    }

    private func connect(_ ready: Engine.Ready) {
        checking = false
        guard let port = ready.port, let key = ready.key else { return showError() }
        look()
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

    // MARK: - What the phone and the engine are doing

    private func look() {
        guard !checking, let now = Engine.activity() else { return }
        let phone = self.phone.state
        if now.vpn != phone.vpn { Engine.vpn(phone.vpn) }
        if !background.asleep {
            let reason = now.rules.reason(phone)
            if reason != now.held ?? "" { Engine.hold(reason) }
        }
        // A locked phone stops downloading sooner or later, so the screen stays on meanwhile.
        UIApplication.shared.isIdleTimerDisabled = now.downloading > 0
        background.update(now)
    }

    @objc private func returned() {
        background.returned()
        recheck()
    }

    @objc private func left() {
        look()
        background.left()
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
        guard pageReady, !checking, owns(web.url) else { return }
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
    private func run(_ script: String, _ values: [String: Any] = [:]) {
        guard owns(web.url) else { return }
        web.callAsyncJavaScript(script, arguments: values, in: nil, in: .page) { result in
            if case .failure(let error) = result { Log.note("page: \(error.localizedDescription)") }
        }
    }

    // MARK: - What the page asks for

    /// Opens one of the page's own links. Only called when someone tapped it.
    private func follow(_ link: URL) {
        let whole = link.absoluteString
        guard let scheme = link.scheme, let what = whole.dropFirst(scheme.count + 1).removingPercentEncoding else { return }
        switch scheme {
        case "electromagnet-file": openFile(what)
        case "electromagnet-folder" where what == "pick": pickFolder()
        case "electromagnet-folder": useFolder("", label: "")
        case "electromagnet-save": save(what)
        default: break
        }
    }

    /// Offers a finished file to the app you choose.
    private func openFile(_ link: String) {
        guard let file = Engine.download(at: link) else {
            return say("That file couldn’t be opened. You’ll find your downloads in the Files app.")
        }
        let share = UIActivityViewController(activityItems: [file], applicationActivities: nil)
        share.popoverPresentationController?.sourceView = view
        present(share, animated: true)
    }

    /// `what` is a path of the engine and a file name, on two lines. Only a copy
    /// of the list and .torrent files can be saved this way.
    private func save(_ what: String) {
        let parts = what.split(separator: "\n", maxSplits: 1)
        guard parts.count == 2, let port, parts[0].wholeMatch(of: #/backup|torrents/[0-9a-f]{40}/torrent/#) != nil else { return }
        let name = parts[1].map { "/:\\".contains($0) || $0.isNewline ? "_" : String($0) }.joined().suffix(120)
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        saved = folder.appendingPathComponent(name.hasPrefix(".") ? "_\(name)" : String(name))
        web.startDownload(using: URLRequest(url: URL(string: "http://127.0.0.1:\(port)/api/\(parts[0])")!)) { $0.delegate = self }
    }

    private func pickFolder() {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.folder])
        picker.directoryURL = Engine.downloads
        picker.delegate = self
        present(picker, animated: true)
    }

    private func useFolder(_ id: String, label: String) {
        Engine.choose(folder: id, label: label)
        run("dispatchEvent(new CustomEvent('electromagnet:folder'))")
    }

    private func say(_ text: String) {
        let alert = UIAlertController(title: nil, message: text, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        present(alert, animated: true)
    }

    // MARK: - Screens

    /// The dark mode is black, or grey if the page says so. The light one stays as it is.
    private func changeLook(_ look: String) {
        guard ["grey", "black"].contains(look) else { return }
        UserDefaults.standard.set(look == "grey", forKey: "grey")
        paint()
    }

    /// Everything around the page: behind the status bar, and before it is there.
    private func paint() {
        let ground = UIColor(named: UserDefaults.standard.bool(forKey: "grey") ? "CanvasGrey" : "Canvas")
        view.backgroundColor = ground
        web.backgroundColor = ground
        web.scrollView.backgroundColor = ground
    }

    private func setUpWeb() {
        let settings = WKWebViewConfiguration()
        settings.allowsInlineMediaPlayback = true
        settings.applicationNameForUserAgent = "Mobile/15E148 ElectromagnetPhone" // the page leaves out what only makes sense on a computer
        web = WKWebView(frame: .zero, configuration: settings)
        web.navigationDelegate = self
        web.allowsLinkPreview = false
        web.isOpaque = false
        web.scrollView.contentInsetAdjustmentBehavior = .never // the page keeps clear of the bottom edge itself
        web.isHidden = true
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
        let crystal = UIImageView(image: UIImage(named: "Crystal"))
        message.textColor = UIColor(named: "Ink")
        message.font = .preferredFont(forTextStyle: .body)
        message.adjustsFontForContentSizeCategory = true
        message.textAlignment = .center
        message.numberOfLines = 0
        starting.axis = .vertical
        starting.alignment = .center
        starting.spacing = 32
        starting.addArrangedSubview(crystal)
        starting.addArrangedSubview(message)
        starting.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(starting)
        NSLayoutConstraint.activate([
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
}

extension MainViewController: WKNavigationDelegate {
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let url = action.request.url
        if let url, owns(action.sourceFrame.request.url) {
            // The page itself says when its colours change. Everything else takes a tap on a link.
            if url.scheme == "electromagnet-look" { changeLook(String(url.absoluteString.dropFirst("electromagnet-look:".count))) }
            else if url.scheme?.hasPrefix("electromagnet-") == true, action.navigationType == .linkActivated { follow(url) }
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
        Log.note("page didn't load: \(error.localizedDescription)")
        if !pageReady { showError() }
    }

    /// iOS closes the page to save memory now and then.
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        pageReady = false
        recheck()
    }
}

extension MainViewController: WKDownloadDelegate {
    func download(_ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String, completionHandler: @escaping (URL?) -> Void) {
        guard let saved, (response as? HTTPURLResponse)?.statusCode == 200, owns(response.url) else { return completionHandler(nil) }
        try? FileManager.default.createDirectory(at: saved.deletingLastPathComponent(), withIntermediateDirectories: true)
        completionHandler(saved)
    }

    func downloadDidFinish(_ download: WKDownload) {
        guard let saved else { return }
        present(UIDocumentPickerViewController(forExporting: [saved], asCopy: true), animated: true)
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        Log.note("could not save: \(error.localizedDescription)")
        say("That couldn’t be saved.")
    }
}

extension MainViewController: UIDocumentPickerDelegate {
    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let url = urls.first else { return }
        // Picking the normal folder is the same as going back to it.
        if Engine.realPath(url.path) == Engine.realPath(Engine.downloads.path) { return useFolder("", label: "") }
        guard let id = ChosenFolder.keep(url) else {
            return say("Torrents can’t be saved in that folder. Choose one that is on your iPhone, not in iCloud Drive.")
        }
        useFolder(id, label: url.lastPathComponent)
    }
}
