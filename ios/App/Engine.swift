import Foundation
import NodeMobile

/// The torrent engine, running inside this app. It answers only on 127.0.0.1,
/// and only to whoever has its key, which is kept in the app's private storage.
enum Engine {
    /// What the engine says about itself: where to reach it, or what went wrong.
    struct Ready: Decodable {
        var port: Int?
        var key: String?
        var checked: String?
        var error: String?
    }

    private struct Status: Decodable {
        var downloading: Int
    }

    private static let files = FileManager.default
    private static let folder = files.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("engine")
    private static let status = folder.appendingPathComponent("status")

    /// The app's own folder in the Files app.
    static let downloads = files.urls(for: .documentDirectory, in: .userDomainMask)[0]

    /// Starts the engine. It then runs for as long as iOS keeps the app alive.
    static func start() {
        let data = folder.appendingPathComponent("data")
        do {
            // Left over from last time; the new engine writes its own.
            try? files.removeItem(at: status)
            for folder in [data, status, downloads] { try files.createDirectory(at: folder, withIntermediateDirectories: true) }
            // Downloads can be large, and can always be downloaded again.
            try keepOutOfBackups(folder)
            try keepOutOfBackups(downloads)
        } catch {
            NSLog("could not prepare the folders: %@", error.localizedDescription)
            return fail("could not start")
        }
        let code = Bundle.main.bundleURL.appendingPathComponent("engine")
        let arguments = ["node", code.appendingPathComponent("engine.mjs").path, data.path, downloads.path,
                         code.appendingPathComponent("public").path, status.path]
        let thread = Thread {
            run(arguments)
            fail("stopped")
        }
        thread.name = "engine"
        thread.stackSize = 8 << 20
        thread.start()
    }

    /// Nil while it is starting.
    static func ready() -> Ready? { read("ready.json") }

    /// Whether anything is downloading right now.
    static var isDownloading: Bool { (read("status.json") as Status?).map { $0.downloading > 0 } ?? false }

    /// Asks the engine to check that it can still be reached, and to fix it if not.
    /// It answers by putting the same text in `Ready.checked`.
    static func check(_ id: String) {
        try? Data(id.utf8).write(to: status.appendingPathComponent("check"), options: .atomic)
    }

    /// The file a page link points to, or nil if it isn't really inside the downloads folder.
    static func download(at path: String) -> URL? {
        guard !path.isEmpty, !path.contains("\0"),
              let root = realPath(downloads.path), let file = realPath(downloads.path + "/" + path), file.hasPrefix(root + "/") else { return nil }
        let url = URL(fileURLWithPath: file)
        return (try? url.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true ? url : nil
    }

    /// The path with every link and ".." followed, or nil if nothing is there.
    private static func realPath(_ path: String) -> String? {
        guard let real = realpath(path, nil) else { return nil }
        defer { free(real) }
        return String(cString: real)
    }

    private static func read<T: Decodable>(_ name: String) -> T? {
        guard let data = try? Data(contentsOf: status.appendingPathComponent(name)) else { return nil }
        return try? JSONDecoder().decode(T.self, from: data)
    }

    private static func fail(_ why: String) {
        try? Data("{\"error\":\"\(why)\"}".utf8).write(to: status.appendingPathComponent("ready.json"), options: .atomic)
    }

    private static func keepOutOfBackups(_ folder: URL) throws {
        var folder = folder
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try folder.setResourceValues(values)
    }

    private static func run(_ arguments: [String]) {
        // Node expects its arguments one after another in a single block of memory,
        // and keeps using it, so it is never freed.
        let text = arguments.map { Array($0.utf8CString) }
        let block = UnsafeMutablePointer<CChar>.allocate(capacity: text.reduce(0) { $0 + $1.count })
        var argv: [UnsafeMutablePointer<CChar>?] = []
        var next = block
        for argument in text {
            next.initialize(from: argument, count: argument.count)
            argv.append(next)
            next += argument.count
        }
        argv.append(nil)
        _ = argv.withUnsafeMutableBufferPointer { node_start(Int32(arguments.count), $0.baseAddress!) }
    }
}
