import Network
import XCTest

/// Uses the app in an iPhone Simulator the way a person would, and asks the engine
/// and the disk whether it really happened. Started by ios/simulator/run.sh, which
/// installs the app anew before every test.
final class AppTests: XCTestCase {
    private let app = XCUIApplication()
    private let settings = ProcessInfo.processInfo.environment
    private var page: XCUIElement { app.webViews.firstMatch }
    private var phone: XCUIApplication { XCUIApplication(bundleIdentifier: "com.apple.springboard") }

    override func setUp() {
        continueAfterFailure = false
    }

    override func tearDown() {
        if let run = testRun, run.totalFailureCount > 0 {
            photo("failed")
            note(app.debugDescription)
            note((try? text(at: "Library/notes.log")) ?? "The app left no notes.")
        }
    }

    // MARK: - The engine as it is released, and the real internet

    func testSearchAndDownload() throws {
        app.launch()
        seen("Add a torrent", 90)
        seen("No torrents")
        photo("start")
        try signIn()

        press("Settings", opens: "Speed")
        XCTAssert(folderLine.label.contains("On My iPhone/ElectroMagnet"), folderLine.label)
        XCTAssertFalse(thing("Keep running in the background").exists, "iOS has no such setting")
        photo("settings")
        press("Licences", opens: "ElectroMagnet is open source under the MIT licence. It’s built with the software below.")
        XCTAssert(page.staticTexts.containing(NSPredicate(format: "label CONTAINS 'librqbit'")).firstMatch.waitForExistence(timeout: 20))
        close()
        close()

        press("Search", opens: "Add torrent")
        let box = page.textFields.firstMatch
        XCTAssert(box.waitForExistence(timeout: 10))
        box.tap()
        box.typeText(try XCTUnwrap(settings["SEARCH"]) + "\n")
        let results = page.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Download '"))
        XCTAssert(results.firstMatch.waitForExistence(timeout: 90), "the search found nothing")
        sleep(3) // for the pictures
        photo("search")
        results.firstMatch.tap()
        XCTAssert(page.buttons.matching(NSPredicate(format: "label ENDSWITH ' added'")).firstMatch.waitForExistence(timeout: 60), "the torrent wasn't added")
        close()
        allow()
        try until("it arrived", 400) { $0["status"] as? String == "seeding" }
        photo("finished")
        try checkSizes()

        // A finished file can be handed to another app.
        try row().tap()
        let open = page.links.matching(NSPredicate(format: "label ENDSWITH 'in another app'")).firstMatch
        XCTAssert(open.waitForExistence(timeout: 60), "the file list didn't appear")
        photo("detail")
        reach(open).tap()
        XCTAssert(app.otherElements["ActivityListView"].waitForExistence(timeout: 60), "the share sheet didn't appear")
        photo("share")
    }

    // MARK: - Adding

    func testMagnetLink() throws {
        try start()
        try openLink(magnet("first test file"))
        seen("Start download", 60)
        photo("magnet")
        XCTAssertEqual(try torrents().count, 0, "it started without asking")
        press("Start download")
        allow()
        try until("it arrived", 180) { $0["status"] as? String == "seeding" }
        try checkContents("first test file.bin")
    }

    func testTorrentFileAndChoosing() throws {
        try start()
        app.open(URL(fileURLWithPath: try folder("SHARED").appendingPathComponent("three files.torrent").path))
        seen("three files.torrent", 60)
        XCTAssertEqual(try torrents().count, 0, "it started without asking")
        press("Choose the files first")
        press("Start download")
        // The list of its files opens by itself, with every one ticked.
        seen("3 of 3 files, 6 MB")
        XCTAssertEqual(try torrent()["status"] as? String, "choosing", "it started without waiting for the choice")
        press("one.bin")
        press("three.bin")
        seen("1 of 3 files, 2 MB")
        photo("choosing")
        press("Download 2 MB")
        try until("only that one arrived", 120) { $0["status"] as? String == "seeding" && $0["length"] as? Int == 2 << 20 }
        try checkContents("three files/two.bin")
        // The engine may create the others, but nothing of them may arrive.
        for name in ["one.bin", "three.bin"] { XCTAssertLessThan(size("Documents/three files/\(name)"), 1 << 20, "\(name) arrived, and wasn't wanted") }
    }

    // MARK: - Controls

    func testPausingAndRules() throws {
        try start()
        try slowly()
        try add("first test file")
        allow()
        try until("it downloads", 60) { ($0["downloaded"] as? Int ?? 0) > 0 }

        press("Sort and filter", opens: "Pause everything")
        press("Pause everything")
        try until("everything rests", 20) { $0["waitingFor"] as? String == "all" }
        seen("Everything is paused")
        photo("all-paused")
        press("Sort and filter", opens: "Resume everything")
        press("Resume everything")
        try until("it goes on", 30) { $0["status"] as? String == "downloading" }

        // Simulators have no battery, so they never charge.
        press("Settings", opens: "Speed")
        press("Only while charging")
        try until("it waits for the charger", 30) { $0["waitingFor"] as? String == "charging" }
        let before = try torrent()["downloaded"] as? Int
        sleep(6)
        XCTAssertEqual(try torrent()["downloaded"] as? Int, before, "nothing may arrive while it waits")
        close()
        seen("Waiting for the charger")
        photo("waiting")
        press("Settings", opens: "Speed")
        press("Only while charging")
        try until("it goes on", 30) { $0["status"] as? String == "downloading" }
    }

    /// More connections, but nothing an iPhone app can't do: no router, and no way to the VPN settings.
    func testMaxSeeds() throws {
        try start()
        try slowly()
        try add("first test file")
        allow()
        try until("it downloads", 60) { ($0["downloaded"] as? Int ?? 0) > 0 }
        press("Settings", opens: "Speed")
        press("Max seeds")
        seen("Turn on a VPN first?")
        photo("max-seeds")
        XCTAssertFalse(thing("Open VPN settings").exists, "iOS has no link to those")
        XCTAssertFalse(page.staticTexts.containing(NSPredicate(format: "label CONTAINS 'router'")).firstMatch.exists)
        press("Turn on without a VPN")
        XCTAssert(eventually(30) { (try? self.api("settings") as? [String: Any])?["maxSeeds"] as? Bool == true }, "it isn't on")
        let now = try XCTUnwrap(try api("settings") as? [String: Any])
        XCTAssertEqual(now["direct"] as? Bool, false, "it must not ask the router for anything")
        XCTAssertEqual(now["vpn"] as? Bool, false, "the app has to say whether there is a VPN")
        seen("More connections. Everyone who shares a torrent can see your internet address.")
        try until("the torrent goes on", 60) { $0["status"] as? String == "downloading" && ($0["downloadSpeed"] as? Int ?? 0) > 0 }
        let room = try text(at: "Library/notes.log").components(separatedBy: "room for ").last.flatMap { Int($0.prefix { $0.isNumber }) } ?? 0
        XCTAssertGreaterThan(room, 1000, "too few connections are possible")
    }

    func testHoldAndDelete() throws {
        try start()
        try slowly()
        try add("first test file")
        allow()
        try until("it downloads", 60) { ($0["downloaded"] as? Int ?? 0) > 0 }
        try row().press(forDuration: 1.2)
        for line in ["Pause", "Details", "Copy magnet link", "Remove from the list", "Remove and delete files"] { seen(line) }
        photo("menu")
        press("Pause")
        try until("it pauses", 20) { $0["status"] as? String == "paused" }
        try row().press(forDuration: 1.2)
        press("Resume")
        try api("settings", ["downloadLimit": -1])
        try until("it arrived", 180) { $0["status"] as? String == "seeding" }
        try checkContents("first test file.bin")
        try row().press(forDuration: 1.2)
        press("Remove and delete files")
        XCTAssertEqual(try torrents().count, 1, "deleting takes a second tap")
        press("Tap again to delete the files")
        seen("No torrents", 30)
        XCTAssertEqual(try torrents().count, 0)
        XCTAssertFalse(exists("Documents/first test file.bin"), "the file is still there")
    }

    func testBackup() throws {
        try start()
        try add("second test file")
        allow()
        try until("it arrived", 120) { $0["status"] as? String == "seeding" }
        press("Settings", opens: "Speed")
        press("Save a copy")
        let save = app.buttons.matching(NSPredicate(format: "label IN {'Save', 'Move', 'Export'}")).firstMatch
        XCTAssert(save.waitForExistence(timeout: 60), "iOS didn't ask where to save it")
        sleep(3)
        photo("backup")
        save.tap()
        let copy = "Documents/ElectroMagnet list.json"
        XCTAssert(eventually(120) { self.exists(copy) }, "the copy wasn't saved")
        XCTAssert(try text(at: copy).contains("second%20test%20file"), "the torrent isn't in the copy")

        XCTAssert(eventually(60) { !save.exists }, "the picker stays open")
        let hash = try XCTUnwrap(try torrent()["infoHash"] as? String)
        try api("torrents/\(hash)?deleteFiles=1", method: "DELETE")
        openPicker { self.press("Put a copy back") }
        choose("ElectroMagnet list")
        try until("it is back, and downloads again", 120) { $0["infoHash"] as? String == hash && $0["status"] as? String == "seeding" }
    }

    /// A folder outside the app, picked with the phone's own picker.
    func testChosenFolder() throws {
        let films = try folder("FILMS")
        try start()
        press("Settings", opens: "Speed")
        openPicker { self.press(self.folderLine) }
        pick("Films")
        XCTAssert(eventually(30) { (try? self.api("settings") as? [String: Any])?["downloadDir"] as? String == "Films" }, "the folder isn't used")
        XCTAssert(eventually(30) { self.folderLine.label.contains("Films") }, folderLine.label)
        photo("folder")
        close()
        try add("second test file")
        allow()
        try until("it arrived there", 120) { $0["status"] as? String == "seeding" }
        let file = films.appendingPathComponent("second test file.bin")
        XCTAssertEqual(try Data(contentsOf: file), try shared("second test file.bin"))
        XCTAssertFalse(exists("Documents/second test file.bin"))

        // The access lasts after the app was closed.
        app.terminate()
        try start()
        try until("it still has the file", 60) { $0["status"] as? String == "seeding" }
        try add("test tone")
        try until("new ones go there too", 60) { $0["name"] as? String == "test tone.wav" && $0["status"] as? String == "seeding" }
        XCTAssertEqual(try Data(contentsOf: films.appendingPathComponent("test tone.wav")), try shared("test tone.wav"))
        for one in try torrents() { try api("torrents/\(one["infoHash"] ?? "")?deleteFiles=1", method: "DELETE") }
        XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: films.path).filter { !$0.hasPrefix(".") }, [], "files are left in the folder")
    }

    // MARK: - In the background

    /// What iOS allows every app: it goes on for a while, then pauses, and carries on when opened.
    func testBackground() throws {
        try start()
        try slowly()
        try add("first test file")
        allow()
        try until("it downloads", 60) { ($0["downloaded"] as? Int ?? 0) > 0 }
        let first = try XCTUnwrap(try torrent()["downloaded"] as? Int)
        XCUIDevice.shared.press(.home)
        sleep(15)
        let second = try XCTUnwrap(try torrent()["downloaded"] as? Int)
        note("In 15 seconds in the background, \(second - first) bytes arrived.")
        XCTAssertGreaterThan(second - first, Self.slow * 5, "it must go on right after leaving the app")
        sleep(40)
        note("After 55 seconds in the background, the engine \((try? torrent()) == nil ? "is paused by iOS" : "still answers").")
        app.activate()
        seen("Add a torrent", 60)
        try api("settings", ["downloadLimit": -1])
        try until("it finishes", 180) { $0["status"] as? String == "seeding" }
        try checkContents("first test file.bin")
        note(try text(at: "Library/notes.log"))
    }

    /// iOS takes the connections of a paused app away. Here the test does. Coming back has to repair that.
    func testComingBack() throws {
        try start()
        try slowly()
        try add("first test file")
        allow()
        try until("some of it arrived", 60) { ($0["progress"] as? Double ?? 0) > 0.1 }
        try Data().write(to: inside("Library/lose-connections"))
        XCTAssert(eventually(30) { (try? self.text(at: "Library/notes.log"))?.contains("the connections are gone") == true })
        XCTAssertThrowsError(try torrents(), "the engine should be out of reach now")
        XCUIDevice.shared.press(.home)
        sleep(5)
        app.activate()
        XCTAssert(eventually(60) { (try? self.signIn()) != nil }, "the engine didn't come back")
        try until("it carries on where it was", 60) { ["downloading", "seeding"].contains($0["status"] as? String) && ($0["progress"] as? Double ?? 0) > 0.1 }
        try openLink(magnet("second test file"))
        seen("Start download", 60)
        press("Start download")
        try api("settings", ["downloadLimit": -1])
        XCTAssert(eventually(180) { (try? self.torrents())?.filter { $0["status"] as? String == "seeding" }.count == 2 }, "the downloads didn't finish")
        try checkContents("first test file.bin")
        try checkContents("second test file.bin")
        photo("back")
    }

    // MARK: - Playing

    func testPlaying() throws {
        try start()
        try add("test tone")
        allow()
        try until("it arrived", 60) { $0["status"] as? String == "seeding" }
        try row().tap()
        press("Play")
        seen("Close preview", 30)
        let pause = page.buttons.matching(NSPredicate(format: "label ==[c] 'pause'")).firstMatch
        let plays = pause.waitForExistence(timeout: 60)
        photo("player")
        XCTAssert(plays, "the sound doesn't play")
    }

    // MARK: - The look

    /// Black in the dark, or grey with a switch, and light otherwise. Also behind the status bar, and after a restart.
    func testLook() throws {
        try mode("dark")
        defer { try? mode("light") }
        try start()
        ground([0, 0, 0], "it begins black")
        photo("black")
        press("Settings", opens: "Speed")
        press("Grey dark mode")
        close()
        ground([0x25, 0x26, 0x28], "it is grey")
        photo("grey")
        app.terminate()
        try start()
        ground([0x25, 0x26, 0x28], "it is still grey after a restart")
        try mode("light")
        ground([0xF7, 0xF7, 0xF5], "it is light when the phone is")
        photo("light")
        press("Settings", opens: "Speed")
        XCTAssert(eventually(20) { (self.colours([(0.5, 0.002)]).first?.first ?? 255) < 200 }, "behind the clock it has to dim like the rest")
        photo("light-settings")
        try mode("dark")
        press("Grey dark mode")
        close()
        ground([0, 0, 0], "it is black again")
        XCUIDevice.shared.press(.home)
        sleep(3)
        photo("home")
    }

    /// Changes the phone to dark or light, see run.sh.
    private func mode(_ wanted: String) throws { try wanted.write(to: folder("RESULTS").appendingPathComponent("appearance"), atomically: true, encoding: .utf8) }

    /// Checks the colour at the very top of the screen, and at the edge of the page.
    private func ground(_ wanted: [Int], _ what: String, line: UInt = #line) {
        var found: [[Int]] = []
        let same = eventually(30) {
            found = self.colours([(0.5, 0.002), (0.012, 0.5)])
            return found.count == 2 && found.allSatisfy { zip($0, wanted).allSatisfy { abs($0 - $1) < 4 } }
        }
        XCTAssert(same, "\(what): \(found) instead of \(wanted)", line: line)
    }

    /// The colours of the screen at these places, given as parts of its width and height.
    private func colours(_ places: [(Double, Double)]) -> [[Int]] {
        guard let screen = XCUIScreen.main.screenshot().image.cgImage, let plain = CGColorSpace(name: CGColorSpace.sRGB) else { return [] }
        return places.compactMap { x, y in
            let at = CGRect(x: Int(x * Double(screen.width - 1)), y: Int(y * Double(screen.height - 1)), width: 1, height: 1)
            guard let dot = screen.cropping(to: at) else { return nil }
            var bytes = [UInt8](repeating: 0, count: 4)
            let drawn = bytes.withUnsafeMutableBytes { memory -> Bool in
                guard let canvas = CGContext(data: memory.baseAddress, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4, space: plain, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
                canvas.draw(dot, in: CGRect(x: 0, y: 0, width: 1, height: 1))
                return true
            }
            return drawn ? bytes[0..<3].map(Int.init) : nil
        }
    }

    // MARK: - The rules themselves

    func testRulesAboutThePhone() {
        let free = PhoneState(vpn: false, wifi: true, charging: false, battery: 0.5)
        XCTAssertEqual(PhoneRules().reason(PhoneState()), "", "without rules anything goes")
        XCTAssertEqual(PhoneRules(wifiOnly: true).reason(free), "")
        XCTAssertEqual(PhoneRules(wifiOnly: true).reason(PhoneState(vpn: true)), "wifi")
        XCTAssertEqual(PhoneRules(vpnOnly: true).reason(free), "vpn")
        XCTAssertEqual(PhoneRules(vpnOnly: true).reason(PhoneState(vpn: true)), "")
        XCTAssertEqual(PhoneRules(chargingOnly: true).reason(free), "charging")
        XCTAssertEqual(PhoneRules(chargingOnly: true, batterySaver: true).reason(PhoneState(charging: true, battery: 0.1)), "")
        XCTAssertEqual(PhoneRules(batterySaver: true).reason(PhoneState(battery: 0.19)), "battery")
        XCTAssertEqual(PhoneRules(batterySaver: true).reason(PhoneState(battery: 0.2)), "")
        XCTAssertEqual(PhoneRules(batterySaver: true).reason(PhoneState(battery: -1)), "", "unknown isn't low")
        XCTAssertEqual(PhoneRules().reasonAsleep, "")
        XCTAssertEqual(PhoneRules(wifiOnly: true, vpnOnly: true).reasonAsleep, "vpn")
        for name in ["utun3", "ipsec0", "ppp0"] { XCTAssert(PhoneState.isVPN(name), name) }
        for name in ["en0", "pdp_ip0", "lo0", nil] { XCTAssertFalse(PhoneState.isVPN(name)) }
    }

    // MARK: - Using the screen

    private func start() throws {
        app.launchEnvironment["TEST_PEER"] = settings["PEER"]
        app.launch()
        seen("Add a torrent", 120)
        var problem: Error?
        XCTAssert(eventually(30) {
            do { try self.signIn(); return true } catch { problem = error; return false }
        }, "the engine doesn't answer: \(problem.map { "\($0)" } ?? "")")
    }

    private func thing(_ label: String) -> XCUIElement {
        page.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
    }

    private func seen(_ label: String, _ seconds: TimeInterval = 30, line: UInt = #line) {
        XCTAssert(thing(label).waitForExistence(timeout: seconds), "“\(label)” isn't on the screen", line: line)
    }

    private func press(_ label: String, line: UInt = #line) {
        seen(label, line: line)
        let buttons = page.buttons.matching(NSPredicate(format: "label == %@", label)).allElementsBoundByIndex
        // Fields for files are there, but too small to see. People tap the text that belongs to them.
        press(buttons.first { $0.frame.width > 4 } ?? page.staticTexts.matching(NSPredicate(format: "label == %@", label)).firstMatch.existing ?? thing(label), line: line)
    }

    /// Presses a button until what it opens is there. A busy simulator can miss a tap, and a person would just tap again.
    private func press(_ label: String, opens: String, line: UInt = #line) {
        for _ in 0..<3 {
            press(label, line: line)
            // Looking can take a busy simulator minutes, so it looks once more before tapping again.
            if thing(opens).waitForExistence(timeout: 15) || thing(opens).exists { return }
        }
        XCTFail("“\(label)” doesn't open anything", line: line)
    }

    private func press(_ element: XCUIElement, line: UInt = #line) {
        XCTAssert(element.waitForExistence(timeout: 30), "it isn't on the screen", line: line)
        reach(element).tap()
    }

    private func reach(_ element: XCUIElement) -> XCUIElement {
        for _ in 0..<8 where !element.isHittable {
            app.swipeUp(velocity: .slow)
            sleep(2) // until it has come to rest
        }
        return element
    }

    private func close() {
        let buttons = page.buttons.matching(NSPredicate(format: "label == 'Close'"))
        (buttons.allElementsBoundByIndex.first { $0.isHittable } ?? buttons.firstMatch).tap()
    }

    /// Where new torrents are saved, in the settings.
    private var folderLine: XCUIElement { page.links.matching(NSPredicate(format: "label BEGINSWITH 'Save to'")).firstMatch }

    /// The newest torrent, in the list on the screen.
    private func row() throws -> XCUIElement {
        let name = try XCTUnwrap(try torrent()["name"] as? String)
        // All that a row says is one text to iOS, and it begins with the name.
        let row = page.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@ AND label CONTAINS ' · '", name)).firstMatch
        XCTAssert(row.waitForExistence(timeout: 60), "\(name) isn't in the list")
        return row
    }

    /// With the first download the app asks whether it may say when something is finished.
    private func allow() {
        let button = phone.alerts.buttons["Allow"]
        if button.waitForExistence(timeout: 45) { button.tap() }
    }

    /// Opens a link the way another app does. iOS may ask first.
    private func openLink(_ link: String) throws {
        XCUIDevice.shared.system.open(try XCTUnwrap(URL(string: link)))
        let ask = phone.buttons["Open"]
        if ask.waitForExistence(timeout: 10) { ask.tap() }
    }

    /// Opens the phone's own picker, tapping again if nothing happens. How often that was needed is noted.
    private func openPicker(_ press: () -> Void) {
        let there = { self.app.buttons["Browse"].exists || self.app.buttons["BackButton"].exists }
        for tap in 1...3 {
            press()
            if eventually(60, there) { return note("The picker opened after tap \(tap).") }
            photo("no-picker-\(tap)")
        }
        XCTFail("the picker doesn't open")
    }

    /// Picks a file from the app's own folder, in the phone's own picker.
    private func choose(_ name: String) {
        find(name, by: ["On My iPhone", "ElectroMagnet"]).tap()
        let open = app.buttons["Open"]
        if open.waitForExistence(timeout: 5), open.isEnabled { open.tap() }
    }

    /// Goes to a folder next to the app's own one, in the phone's own picker, and uses that.
    private func pick(_ name: String) {
        find(name, by: ["On My iPhone"]).tap()
        let open = app.buttons["Open"]
        XCTAssert(eventually(60) { open.exists && open.isEnabled }, "the folder can't be used")
        sleep(3)
        photo("picker")
        open.tap()
    }

    /// Finds something in the picker, wherever that starts: it may show recent files, or the folder used last.
    private func find(_ name: String, by way: [String]) -> XCUIElement {
        let cell = { (label: String) -> XCUIElement in
            let named = NSPredicate(format: "label CONTAINS %@", label)
            let itself = self.app.cells.matching(named).firstMatch
            return itself.exists ? itself : self.app.cells.containing(named).firstMatch
        }
        let browse = app.buttons["Browse"], back = app.buttons["BackButton"]
        let end = Date().addingTimeInterval(300)
        var step = 0
        while Date() < end {
            sleep(3) // folders slide in
            if cell(name).exists { return cell(name) }
            step += 1
            photo("looking-for-\(name)-\(step)")
            if let place = way.reversed().first(where: { cell($0).exists }) {
                note("In the picker: going into \(place)")
                cell(place).tap()
            } else if browse.exists, !browse.isSelected {
                note("In the picker: Browse")
                browse.tap()
            } else if back.exists {
                note("In the picker: back to \(back.label)")
                back.tap()
            } else {
                note("In the picker: nothing to go by")
            }
        }
        XCTFail("\(name) isn't in the picker")
        return cell(name)
    }

    // MARK: - Asking the engine

    private static let slow = 250_000 // bytes a second, so there is time to test
    private var cookie = ""

    private func signIn() throws {
        cookie = ""
        let secret = try JSONSerialization.jsonObject(with: Data(try text(at: "Library/Application Support/engine/data/secret.json").utf8)) as? [String: Any]
        try api("login", ["secret": XCTUnwrap(secret?["token"])])
    }

    @discardableResult
    private func api(_ path: String, _ body: [String: Any]? = nil, file: Data? = nil, method: String? = nil) throws -> Any {
        let data = try file ?? body.map { try JSONSerialization.data(withJSONObject: $0) } ?? Data()
        let head = [
            "\(method ?? (body == nil && file == nil ? "GET" : "POST")) /api/\(path) HTTP/1.1", "Host: 127.0.0.1:8787", "Connection: close", "X-Electromagnet: 1",
            "Content-Type: \(file == nil ? "application/json" : "application/x-bittorrent")", "Content-Length: \(data.count)", "Cookie: \(cookie)"
        ]
        let answer = try send(Data((head.joined(separator: "\r\n") + "\r\n\r\n").utf8) + data)
        guard let end = answer.range(of: Data("\r\n\r\n".utf8)) else { throw URLError(.badServerResponse) }
        let lines = String(decoding: answer[..<end.lowerBound], as: UTF8.self).components(separatedBy: "\r\n")
        guard lines[0].hasPrefix("HTTP/1.1 2") else { throw URLError(.badServerResponse, userInfo: ["said": lines[0]]) }
        if let new = lines.first(where: { $0.lowercased().hasPrefix("set-cookie: ") }) { cookie = String(new.dropFirst(12).prefix { $0 != ";" }) }
        return try JSONSerialization.jsonObject(with: answer[end.upperBound...])
    }

    /// Over a plain connection, because iOS keeps the usual web client of a test from unencrypted addresses.
    private func send(_ request: Data) throws -> Data {
        let connection = NWConnection(host: "127.0.0.1", port: 8787, using: .tcp)
        defer { connection.cancel() }
        let outcome = Outcome()
        // Only used on the connection's own queue.
        var answer = Data()
        func receive() {
            connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 20) { data, _, isLast, error in
                if let data { answer += data }
                if isLast || error != nil {
                    if answer.isEmpty { outcome.fail(error.map { "\($0)" } ?? "it said nothing") } else { outcome.set(.success(answer)) }
                } else {
                    receive()
                }
            }
        }
        connection.stateUpdateHandler = { state in
            // "Waiting" means refused, and that it would try again later.
            if case .waiting(let error) = state { outcome.fail("\(error)") }
            if case .failed(let error) = state { outcome.fail("\(error)") }
        }
        connection.start(queue: DispatchQueue(label: "connection"))
        connection.send(content: request, completion: .contentProcessed { _ in })
        receive()
        return try outcome.wait(15)
    }

    /// What came of a request. The first thing that is said counts, whatever the connection says later.
    private final class Outcome: @unchecked Sendable {
        private let lock = NSLock()
        private let there = DispatchSemaphore(value: 0)
        private var result: Result<Data, Error>?

        func set(_ new: Result<Data, Error>) {
            lock.withLock {
                guard result == nil else { return }
                result = new
                there.signal()
            }
        }

        /// Only what the error says is kept, because the connection goes on using the error itself.
        func fail(_ why: String) { set(.failure(URLError(.cannotConnectToHost, userInfo: ["said": why]))) }

        func wait(_ seconds: TimeInterval) throws -> Data {
            _ = there.wait(timeout: .now() + seconds)
            guard let result = lock.withLock({ result }) else { throw URLError(.timedOut) }
            return try result.get()
        }
    }

    private func torrents() throws -> [[String: Any]] {
        guard let all = (try api("torrents") as? [String: Any])?["torrents"] as? [[String: Any]] else { throw URLError(.cannotParseResponse) }
        return all
    }

    /// The newest one.
    private func torrent() throws -> [String: Any] {
        guard let first = try torrents().first else { throw URLError(.fileDoesNotExist) }
        return first
    }

    private func add(_ name: String) throws {
        try api("torrents", file: Data(contentsOf: try folder("SHARED").appendingPathComponent("\(name).torrent")))
    }

    private func slowly() throws { try api("settings", ["downloadLimit": Self.slow]) }

    private func until(_ what: String, _ seconds: TimeInterval, line: UInt = #line, _ wanted: @escaping ([String: Any]) -> Bool) throws {
        let there = eventually(seconds) { (try? self.torrent()).map(wanted) == true }
        XCTAssert(there, "\(what): this didn't happen, but \((try? torrent()).map { "\($0)" } ?? "nothing")", line: line)
    }

    private func eventually(_ seconds: TimeInterval, _ look: () -> Bool) -> Bool {
        let end = Date().addingTimeInterval(seconds)
        repeat {
            if look() { return true }
            Thread.sleep(forTimeInterval: 0.5)
        } while Date() < end
        return false
    }

    // MARK: - Looking at the disk
    // Simulated apps live in ordinary folders of the Mac, which tests may read.

    private func folder(_ name: String) throws -> URL { URL(fileURLWithPath: try XCTUnwrap(settings[name], "\(name) isn't set")) }

    /// The app's own folder. iOS can give it another one when the app is installed again.
    private var home: URL {
        let known = URL(fileURLWithPath: settings["DATA"] ?? "")
        let all = (try? FileManager.default.contentsOfDirectory(at: known.deletingLastPathComponent(), includingPropertiesForKeys: nil)) ?? []
        return all.first {
            let about = NSDictionary(contentsOf: $0.appendingPathComponent(".com.apple.mobile_container_manager.metadata.plist"))
            return about?["MCMMetadataIdentifier"] as? String == "app.electromagnet"
        } ?? known
    }

    private func inside(_ path: String) -> URL { home.appendingPathComponent(path) }

    private func exists(_ path: String) -> Bool { FileManager.default.fileExists(atPath: inside(path).path) }

    private func size(_ path: String) -> Int {
        (try? FileManager.default.attributesOfItem(atPath: inside(path).path)[.size] as? Int) ?? 0
    }

    private func text(at path: String) throws -> String { try String(contentsOf: inside(path), encoding: .utf8) }

    private func shared(_ path: String) throws -> Data { try Data(contentsOf: try folder("SHARED").appendingPathComponent("shared/\(path)")) }

    private func magnet(_ name: String) throws -> String { try String(contentsOf: try folder("SHARED").appendingPathComponent("\(name).magnet"), encoding: .utf8) }

    private func checkContents(_ path: String) throws {
        XCTAssert(try Data(contentsOf: inside("Documents/\(path)")) == shared(path), "\(path) isn't what was shared")
    }

    private func checkSizes() throws {
        let detail = try api("torrents/\(try torrent()["infoHash"] ?? "")") as? [String: Any]
        for file in try XCTUnwrap(detail?["files"] as? [[String: Any]]) {
            let path = try XCTUnwrap(file["path"] as? String)
            XCTAssertEqual(size("Documents/\(path)"), file["length"] as? Int, path)
            note("Downloaded \(path), \(size("Documents/\(path)")) bytes")
        }
    }

    // MARK: - Leaving traces

    private func photo(_ name: String) {
        guard let folder = settings["RESULTS"] else { return }
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: "\(folder)/\(self.name.filter { $0.isLetter }.replacingOccurrences(of: "AppTeststest", with: ""))-\(name).png"))
    }

    /// Written to notes.txt, which run.sh shows at the end.
    private func note(_ text: String) {
        guard let folder = settings["RESULTS"] else { return }
        let file = URL(fileURLWithPath: "\(folder)/notes.txt")
        let before = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        try? (before + text + "\n").write(to: file, atomically: true, encoding: .utf8)
    }
}

private extension XCUIElement {
    var existing: XCUIElement? { exists ? self : nil }
}
