import BackgroundTasks
import UIKit
import UserNotifications

/// Keeps downloads going after the app leaves the screen, as far as iOS allows it.
///
/// Since iOS 26 an app may finish long work that a person started. iOS then shows
/// how far it is on the Lock Screen, with a button to stop it. Before that, or if
/// iOS says no, there is about half a minute, and the rest follows when the app
/// is opened again.
final class Background {
    private let announced = "announced"
    private var grace = UIBackgroundTaskIdentifier.invalid
    private var away = false
    private var last: Engine.Activity?

    /// The long work, once iOS has begun it.
    private var work: BGTask?
    private var asked: String?
    /// Asked for once for everything a person does, not again and again.
    private var mayAsk = true
    private var arrivedBefore: Int64 = 0

    /// True while iOS is about to pause the app. Nothing with a rule may run then.
    private(set) var asleep = false
    /// Called if iOS wakes the app up for the long work.
    var woken: () -> Void = {}

    /// Called every two seconds, also in the background.
    func update(_ now: Engine.Activity) {
        let before = last?.downloading ?? 0
        last = now
        if now.downloading > before {
            mayAsk = true
            askToAnnounce()
        }
        if now.downloading > 0 {
            if mayAsk, !away, work == nil, asked == nil { ask(now) }
            report(now)
        } else {
            finish(success: true)
            if away { sleep() }
        }
        announce(now.done)
    }

    // MARK: - Leaving and coming back

    func left() {
        away = true
        guard grace == .invalid else { return }
        grace = UIApplication.shared.beginBackgroundTask { [weak self] in
            guard let self else { return }
            if self.work == nil { self.sleep() } else { self.endGrace() }
        }
        if last?.downloading ?? 0 == 0 { sleep() }
    }

    func returned() {
        away = false
        asleep = false
        mayAsk = true
        endGrace()
    }

    /// iOS pauses the app in a moment. When it wakes up, connections must not simply
    /// carry on if there are rules, because the VPN or the Wi-Fi may be gone by then.
    private func sleep() {
        guard !asleep else { return }
        asleep = true
        if let reason = last?.rules.reasonAsleep, !reason.isEmpty { Engine.hold(reason) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in self?.endGrace() } // the engine needs a second for that
    }

    private func endGrace() {
        guard grace != .invalid else { return }
        UIApplication.shared.endBackgroundTask(grace)
        grace = .invalid
    }

    // MARK: - Long work

    private func ask(_ now: Engine.Activity) {
        guard #available(iOS 26, *), let app = Bundle.main.bundleIdentifier else { return }
        mayAsk = false
        // Tools that install the app may change its name for iOS, so that is looked up. Each request needs its own.
        let name = "\(app).downloads.\(UUID().uuidString)"
        let known = BGTaskScheduler.shared.register(forTaskWithIdentifier: name, using: .main) { [weak self] task in
            guard let self, self.asked == name else { return task.setTaskCompleted(success: true) }
            self.begin(task)
        }
        guard known else { return Log.note("iOS doesn't know the background work \(name)") }
        do {
            try BGTaskScheduler.shared.submit(BGContinuedProcessingTaskRequest(identifier: name, title: title(now), subtitle: subtitle(now)))
            asked = name
            Log.note("asked iOS for time in the background")
        } catch {
            Log.note("no long background work: \(error)")
        }
    }

    private func begin(_ task: BGTask) {
        work = task
        arrivedBefore = last?.arrived ?? 0
        Log.note("iOS began the background work")
        // Stopped with the button on the Lock Screen, or iOS needs the phone for something else.
        task.expirationHandler = { [weak self] in
            DispatchQueue.main.async {
                guard let self, self.work === task else { return }
                Log.note("iOS ended the background work")
                self.finish(success: false)
                if self.away { self.sleep() }
            }
        }
        if let last { report(last) }
        if asleep {
            asleep = false
            woken()
        }
    }

    private func report(_ now: Engine.Activity) {
        guard #available(iOS 26, *), let work = work as? BGContinuedProcessingTask else { return }
        let arrived = max(0, now.arrived - arrivedBefore)
        // Links whose size isn't known yet have nothing left, but aren't finished either.
        work.progress.totalUnitCount = arrived + max(1, now.left)
        work.progress.completedUnitCount = arrived
        work.updateTitle(title(now), subtitle: subtitle(now))
    }

    private func finish(success: Bool) {
        if let asked, work == nil { BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: asked) }
        work?.setTaskCompleted(success: success)
        work = nil
        asked = nil
    }

    private func title(_ now: Engine.Activity) -> String {
        now.downloading == 1 ? "Downloading a torrent" : "Downloading \(now.downloading) torrents"
    }

    private func subtitle(_ now: Engine.Activity) -> String {
        let size = { (bytes: Int64) in ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) }
        return now.left > 0 ? "\(size(now.left)) left, \(size(now.speed)) per second" : "Looking for people who share it"
    }

    // MARK: - Saying that something is finished

    private func askToAnnounce() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in } // iOS only asks once
    }

    private func announce(_ done: Engine.Activity.Done?) {
        guard let done, done.at > UserDefaults.standard.double(forKey: announced) else { return }
        UserDefaults.standard.set(done.at, forKey: announced)
        guard away else { return }
        let message = UNMutableNotificationContent()
        message.title = "Finished downloading"
        message.body = done.name
        message.sound = .default
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: UUID().uuidString, content: message, trigger: nil))
    }
}
