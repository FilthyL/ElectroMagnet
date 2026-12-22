import XCTest

/// Runs the app in an iPhone Simulator, using it the way a person would.
/// ios/simulator/run.sh starts these and checks the downloaded files afterwards.
final class AppTests: XCTestCase {
    private let app = XCUIApplication()
    private let settings = ProcessInfo.processInfo.environment
    private var page: XCUIElement { app.webViews.firstMatch }

    override func setUp() {
        continueAfterFailure = false
    }

    override func tearDown() {
        if let run = testRun, run.totalFailureCount > 0 { photo("failed-\(name.filter(\.isLetter))-\(Int(Date().timeIntervalSince1970))") }
    }

    /// The engine as it is released: it answers, the page appears, search works
    /// and a torrent from the Internet Archive really arrives.
    func testSearchAndDownload() throws {
        app.launch()
        let add = page.buttons["Search or add a torrent"]
        XCTAssert(add.waitForExistence(timeout: 90), "the interface didn't appear")
        XCTAssert(page.staticTexts["No torrents"].waitForExistence(timeout: 10), "something was left from an earlier test")
        photo("1-start")

        page.buttons["Settings"].tap()
        XCTAssert(page.staticTexts["Files app, On My iPhone, ElectroMagnet"].waitForExistence(timeout: 10))
        photo("2-settings")
        page.buttons["Licences"].tap()
        XCTAssert(page.staticTexts.containing(NSPredicate(format: "label CONTAINS 'Node.js for iPhone'")).firstMatch.waitForExistence(timeout: 10))
        photo("3-licences")
        page.buttons["Close"].firstMatch.tap() // back to the settings
        page.buttons["Close"].firstMatch.tap()

        add.tap()
        let box = page.textFields.firstMatch
        XCTAssert(box.waitForExistence(timeout: 10))
        box.tap()
        box.typeText(try XCTUnwrap(settings["SEARCH"]) + "\n")
        let results = page.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Download '"))
        XCTAssert(results.firstMatch.waitForExistence(timeout: 60), "the search found nothing")
        sleep(3) // for the pictures
        photo("4-search")

        results.firstMatch.tap()
        XCTAssert(page.buttons.matching(NSPredicate(format: "label ENDSWITH ' added'")).firstMatch.waitForExistence(timeout: 60), "the torrent wasn't added")
        page.buttons["Close"].firstMatch.tap()
        sleep(2)
        photo("5-downloading")
        XCTAssert(page.staticTexts["Seeding"].firstMatch.waitForExistence(timeout: 300), "the download didn't finish")
        photo("6-finished")

        // A finished file can be handed to another app.
        page.buttons.matching(NSPredicate(format: "label CONTAINS 'ratio'")).firstMatch.tap()
        let open = page.links.matching(NSPredicate(format: "label ENDSWITH 'in another app'")).firstMatch
        XCTAssert(open.waitForExistence(timeout: 10), "the file list didn't appear")
        photo("7-detail")

        // It can be played from the engine as well.
        page.buttons["Play"].firstMatch.tap()
        let stop = page.buttons["Close preview"]
        XCTAssert(stop.waitForExistence(timeout: 10), "the player didn't open")
        sleep(4)
        photo("7-player")
        stop.tap()

        for _ in 0..<6 where !open.isHittable { app.swipeUp() }
        open.tap()
        XCTAssert(app.otherElements["ActivityListView"].waitForExistence(timeout: 30), "the share sheet didn't appear")
        sleep(2)
        photo("8-share")
    }

    /// A .torrent file opened from another app is shown, and not added by itself.
    func testTorrentFile() throws {
        start()
        let file = URL(fileURLWithPath: try XCTUnwrap(settings["TORRENT"]))
        app.open(file)
        XCTAssert(page.staticTexts[file.lastPathComponent].waitForExistence(timeout: 30), "the .torrent file didn't arrive")
        XCTAssert(page.buttons["Start download"].exists)
        photo("9-torrent-file")
        XCTAssertFalse(page.staticTexts["Downloading"].firstMatch.exists, "it started without asking")
    }

    /// With the test engine: a magnet link from another app, downloaded from a
    /// peer, only after it was confirmed.
    func testMagnetLink() throws {
        start()
        try open(XCTUnwrap(settings["FIRST_MAGNET"]))
        let confirm = page.buttons["Start download"]
        XCTAssert(confirm.waitForExistence(timeout: 30), "the magnet link didn't arrive")
        sleep(3)
        photo("9-magnet")
        XCTAssertFalse(page.staticTexts["Seeding"].firstMatch.exists, "it started without asking")
        XCTAssertFalse(page.staticTexts["Downloading"].firstMatch.exists, "it started without asking")
        confirm.tap()
        XCTAssert(page.staticTexts["Seeding"].firstMatch.waitForExistence(timeout: 180), "the download didn't finish")
        photo("10-from-peer")
    }

    /// With the test engine: after 20 seconds it loses its connections, as if iOS
    /// had taken them. Coming back to the app has to repair that.
    func testComingBack() throws {
        app.launchEnvironment["TEST_LOSE_CONNECTIONS"] = "20"
        start()
        sleep(22)
        XCUIDevice.shared.press(.home)
        sleep(45) // long enough for iOS to pause the app
        photo("11-away")
        app.activate()
        XCTAssert(page.buttons["Search or add a torrent"].waitForExistence(timeout: 60), "the interface didn't come back")
        photo("12-back")
        try open(XCTUnwrap(settings["SECOND_MAGNET"]))
        let confirm = page.buttons["Start download"]
        XCTAssert(confirm.waitForExistence(timeout: 30), "the magnet link didn't arrive")
        confirm.tap()
        // Two torrents by now: the one from the test before, and this one.
        let finished = page.buttons.matching(NSPredicate(format: "label CONTAINS 'ratio'"))
        let both = XCTNSPredicateExpectation(predicate: NSPredicate(format: "count == 2"), object: finished)
        XCTAssertEqual(XCTWaiter.wait(for: [both], timeout: 180), .completed, "the download didn't finish")
        photo("13-second")
    }

    /// With the test engine: a sound is played. Only noted, because simulators on
    /// GitHub's computers have no sound device. The engine's log says what was asked for.
    func testPlayer() throws {
        start()
        try open(XCTUnwrap(settings["TONE_MAGNET"]))
        let confirm = page.buttons["Start download"]
        XCTAssert(confirm.waitForExistence(timeout: 30), "the magnet link didn't arrive")
        confirm.tap()
        let row = page.buttons.matching(NSPredicate(format: "label BEGINSWITH 'test tone' AND label CONTAINS 'ratio'")).firstMatch
        XCTAssert(row.waitForExistence(timeout: 120), "the download didn't finish")
        row.tap()
        let play = page.buttons["Play"].firstMatch
        XCTAssert(play.waitForExistence(timeout: 30))
        play.tap()
        XCTAssert(page.buttons["Close preview"].waitForExistence(timeout: 20), "the player didn't open")
        let pause = page.buttons.matching(NSPredicate(format: "label ==[c] 'pause'")).firstMatch
        note("The sound started playing: \(pause.waitForExistence(timeout: 60))")
        photo("14-player")
        let player = page.otherElements.matching(NSPredicate(format: "label == 'Preview, web dialog'")).firstMatch
        for item in player.descendants(matching: .any).allElementsBoundByIndex where !item.label.isEmpty { note("  \(item.label)") }
    }

    private func start() {
        app.launchEnvironment["TEST_PEER"] = settings["PEER"]
        app.launch()
        XCTAssert(page.buttons["Search or add a torrent"].waitForExistence(timeout: 90), "the interface didn't appear")
    }

    /// Opens a link the way another app does. iOS may ask first.
    private func open(_ link: String) throws {
        XCUIDevice.shared.system.open(try XCTUnwrap(URL(string: link)))
        let ask = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if ask.waitForExistence(timeout: 8) { ask.tap() }
    }

    /// Written to notes.txt, which run.sh shows at the end.
    private func note(_ text: String) {
        guard let folder = settings["PHOTOS"] else { return }
        let file = URL(fileURLWithPath: "\(folder)/notes.txt")
        let before = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        try? (before + text + "\n").write(to: file, atomically: true, encoding: .utf8)
    }

    private func photo(_ name: String) {
        guard let folder = settings["PHOTOS"] else { return }
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: "\(folder)/\(name).png"))
    }
}
