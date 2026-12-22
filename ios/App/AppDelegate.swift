import UIKit
import UserNotifications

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
        // Loses its connections after this many seconds, the way iOS takes them away.
        if let seconds = ProcessInfo.processInfo.environment["TEST_LOSE_CONNECTIONS"].flatMap(Double.init) {
            DispatchQueue.main.asyncAfter(deadline: .now() + seconds) {
                electromagnet_lose_connections()
                Log.note("the connections are gone")
            }
        }
        #endif
        return true
    }

    /// Magnet links and .torrent files opened elsewhere on the phone.
    func application(_ app: UIApplication, open url: URL, options: [UIApplication.OpenURLOptionsKey: Any] = [:]) -> Bool {
        screen.take(url)
    }
}
