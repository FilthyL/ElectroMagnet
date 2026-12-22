import Foundation

/// Folders picked with the phone's own folder picker. iOS gives the app access to
/// those and nothing else, and remembers it in a bookmark.
enum ChosenFolder {
    private static let lock = NSLock()
    /// Folders in use since the app started. Access lasts until it is closed.
    private static var inUse: [String: URL] = [:]
    private static let key = "folders"

    private static var bookmarks: [String: Data] {
        get { UserDefaults.standard.dictionary(forKey: key) as? [String: Data] ?? [:] }
        set { UserDefaults.standard.set(newValue, forKey: key) }
    }

    /// Keeps the access after the app is closed. Returns how the engine should call the
    /// folder, or nil if torrents can't be saved there.
    static func keep(_ url: URL) -> String? {
        guard url.startAccessingSecurityScopedResource() else { return nil }
        // Files in iCloud Drive can be taken off the phone at any moment.
        let cloud = (try? url.resourceValues(forKeys: [.isUbiquitousItemKey]))?.isUbiquitousItem ?? false
        guard !cloud, canWrite(url), let bookmark = try? url.bookmarkData() else {
            url.stopAccessingSecurityScopedResource()
            return nil
        }
        // The same folder as before keeps its name, so that the engine knows it is the same.
        if let known = bookmarks.keys.first(where: { find($0).map(\.path).flatMap(Engine.realPath) == Engine.realPath(url.path) }) {
            url.stopAccessingSecurityScopedResource()
            return known
        }
        let id = UUID().uuidString
        lock.withLock {
            bookmarks[id] = bookmark
            inUse[id] = url
        }
        return id
    }

    /// The folder, or nil if it is gone. Called by the engine too, at any time.
    static func find(_ id: String) -> URL? {
        lock.withLock {
            if let url = inUse[id], FileManager.default.fileExists(atPath: url.path) { return url }
            inUse.removeValue(forKey: id)?.stopAccessingSecurityScopedResource()
            guard let bookmark = bookmarks[id] else { return nil }
            var old = false
            guard let url = try? URL(resolvingBookmarkData: bookmark, bookmarkDataIsStale: &old), url.startAccessingSecurityScopedResource() else { return nil }
            guard FileManager.default.fileExists(atPath: url.path) else {
                url.stopAccessingSecurityScopedResource()
                return nil
            }
            if old, let new = try? url.bookmarkData() { bookmarks[id] = new }
            inUse[id] = url
            return url
        }
    }

    private static func canWrite(_ folder: URL) -> Bool {
        let test = folder.appendingPathComponent(".electromagnet-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: test) }
        return FileManager.default.createFile(atPath: test.path, contents: Data([0]))
    }
}
