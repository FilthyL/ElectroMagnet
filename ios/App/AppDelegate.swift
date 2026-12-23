import UIKit

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    private let screen = MainViewController()

    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = screen
        window.makeKeyAndVisible()
        self.window = window
        #if TESTING
        // Loses its connections when a test leaves this file, the way iOS takes them away.
        let sign = URL.libraryDirectory.appendingPathComponent("lose-connections")
        Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
            guard (try? FileManager.default.removeItem(at: sign)) != nil else { return }
            electromagnet_lose_connections()
            Log.note("the connections are gone")
        }
        #endif
        return true
    }

    /// Magnet links and .torrent files opened elsewhere on the phone.
    func application(_ app: UIApplication, open url: URL, options: [UIApplication.OpenURLOptionsKey: Any] = [:]) -> Bool {
        screen.take(url)
    }
}
