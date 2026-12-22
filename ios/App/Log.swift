import Foundation

/// Notes for whoever is looking into a problem. Never holds keys or links.
enum Log {
    static func note(_ text: String) {
        NSLog("%@", text)
        #if TESTING
        // For the simulator tests, which can't read the system's log.
        let file = URL.libraryDirectory.appendingPathComponent("notes.log")
        let before = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        try? (before + text + "\n").write(to: file, atomically: true, encoding: .utf8)
        #endif
    }
}
