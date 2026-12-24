import Foundation

/// The torrent engine, running inside this app. It answers only on 127.0.0.1,
/// and only to whoever has its key, which is kept in the app's private storage.
enum Engine {
    /// Where to reach it, or what went wrong.
    struct Ready: Decodable {
        var port: Int?
        var key: String?
        var error: String?
    }

    struct Activity: Decodable {
        struct Done: Decodable {
            var name: String
            var at: Double
        }

        var downloading: Int
        /// Bytes per second, bytes still to come, and bytes that arrived since the app was installed.
        var speed: Int64
        var left: Int64
        var arrived: Int64
        var done: Done?
        var held: String?
        var vpn: Bool?
        var rules: PhoneRules
    }

    private static let files = FileManager.default
    /// Starting and checking take a moment, so they happen here, one at a time.
    private static let line = DispatchQueue(label: "engine", qos: .userInitiated)

    /// The app's own folder in the Files app.
    static let downloads = files.urls(for: .documentDirectory, in: .userDomainMask)[0]

    /// Starts the engine. It then runs for as long as iOS keeps the app alive.
    static func start(then: @escaping (Ready) -> Void) {
        line.async {
            let own = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("engine")
            let data = own.appendingPathComponent("data")
            do {
                for folder in [data, downloads] { try files.createDirectory(at: folder, withIntermediateDirectories: true) }
                // Downloads can be large, and can always be downloaded again.
                try keepOutOfBackups(own)
                try keepOutOfBackups(downloads)
            } catch {
                Log.note("could not prepare the folders: \(error.localizedDescription)")
            }
            allowManyConnections()
            answer(electromagnet_begin(data.path, downloads.path) { folder in
                ChosenFolder.find(String(cString: folder)).flatMap { electromagnet_text($0.path) }
            }, then)
        }
    }

    /// For when the app comes back to the screen. iOS may have closed all
    /// connections meanwhile; then the engine starts anew, with another key.
    static func check(then: @escaping (Ready) -> Void) {
        line.async { answer(electromagnet_check(), then) }
    }

    /// What it is doing. Nil while it is starting.
    static func activity() -> Activity? { text(electromagnet_activity()).flatMap(read) }

    static func hold(_ reason: String) { electromagnet_hold(reason) }

    static func vpn(_ on: Bool) { electromagnet_vpn(on) }

    static func choose(folder: String, label: String) { electromagnet_choose(folder, label) }

    /// The file a page link points to, or nil if it isn't really inside the folder.
    /// `link` is the path, with the chosen folder on a line before it if there is one.
    static func download(at link: String) -> URL? {
        let parts = link.split(separator: "\n", maxSplits: 1).map(String.init)
        guard let path = parts.last, !path.contains("\0"),
              let folder = parts.count == 1 ? downloads : ChosenFolder.find(parts[0]),
              let root = realPath(folder.path), let file = realPath(folder.path + "/" + path), file.hasPrefix(root + "/") else { return nil }
        let url = URL(fileURLWithPath: file)
        return (try? url.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true ? url : nil
    }

    /// The path with every link and ".." followed, or nil if nothing is there.
    static func realPath(_ path: String) -> String? {
        guard let real = realpath(path, nil) else { return nil }
        defer { free(real) }
        return String(cString: real)
    }

    private static func answer(_ text: UnsafeMutablePointer<CChar>?, _ then: @escaping (Ready) -> Void) {
        let ready = self.text(text).flatMap(read) ?? Ready(error: "no answer")
        DispatchQueue.main.async { then(ready) }
    }

    private static func text(_ text: UnsafeMutablePointer<CChar>?) -> String? {
        guard let text else { return nil }
        defer { electromagnet_free(text) }
        return String(cString: text)
    }

    private static func read<T: Decodable>(_ json: String) -> T? {
        do {
            return try JSONDecoder().decode(T.self, from: Data(json.utf8))
        } catch {
            Log.note("the engine said something unexpected: \(error)")
            return nil
        }
    }

    /// Every connection counts as an open file, and iOS starts apps with room for only 256.
    private static func allowManyConnections() {
        var limit = rlimit()
        guard getrlimit(RLIMIT_NOFILE, &limit) == 0 else { return }
        limit.rlim_cur = min(limit.rlim_max, rlim_t(OPEN_MAX))
        if setrlimit(RLIMIT_NOFILE, &limit) == 0 { Log.note("room for \(limit.rlim_cur) open files") }
    }

    private static func keepOutOfBackups(_ folder: URL) throws {
        var folder = folder
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try folder.setResourceValues(values)
    }
}
