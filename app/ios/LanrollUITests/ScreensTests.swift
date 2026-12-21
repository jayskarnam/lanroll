import XCTest

/// Walks every screen against the built-in mock NAS (`-demo`) and saves a
/// screenshot of each, to compare with the mockups. Set SCREENSHOT_DIR (or
/// TEST_RUNNER_SCREENSHOT_DIR when running through xcodebuild) to also write PNGs.
final class ScreensTests: XCTestCase {
    private var app: XCUIApplication!

    override func setUp() {
        continueAfterFailure = false
        app = XCUIApplication()
        app.launchArguments = ["-demo"]
        app.launch()
    }

    private func shot(_ name: String) {
        let image = XCUIScreen.main.screenshot()
        let attachment = XCTAttachment(screenshot: image)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
        if let dir = ProcessInfo.processInfo.environment["SCREENSHOT_DIR"], !dir.isEmpty {
            try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
            try? image.pngRepresentation.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
        }
    }

    @discardableResult
    private func wait(_ element: XCUIElement, _ timeout: TimeInterval = 15, file: StaticString = #filePath, line: UInt = #line) -> XCUIElement {
        XCTAssertTrue(element.waitForExistence(timeout: timeout), "missing: \(element)", file: file, line: line)
        return element
    }

    private func text(_ s: String) -> XCUIElement { app.staticTexts[s].firstMatch }

    /// Pairs with the demo admin page code and closes the recovery sheet.
    private func pairAndCloseSheet(screenshots: Bool) {
        wait(app.buttons["demo-pair"]).tap()
        wait(app.buttons["pair-button"])
        if screenshots { shot("02-pair") }
        app.buttons["pair-button"].tap()
        wait(text("Your recovery sheet"))
        if screenshots { shot("03-recovery-sheet") }
        let saved = app.switches["sheet-saved"]
        wait(saved)
        // Tap the switch itself, not the label.
        saved.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
        app.buttons["sheet-done"].tap()
        wait(app.tabBars.buttons["Backup"])
    }

    func testFirstPhoneJourney() {
        wait(text("Back up to your NAS, at home."))
        shot("01-welcome")
        pairAndCloseSheet(screenshots: true)

        shot("04-backup")
        app.buttons["backup-now"].tap()
        wait(app.buttons["backup-now"], 60)  // back once the sync finishes
        wait(text("12 uploaded"), 10)
        shot("05-backup-done")

        app.tabBars.buttons["Library"].tap()
        let first = wait(app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'asset-'")).firstMatch)
        sleep(2)  // let thumbnails load
        shot("06-library")
        first.tap()
        wait(app.buttons["delete-button"]).tap()
        wait(app.buttons["Move to Trash (Face ID)"])
        shot("07-delete-approval")
        app.buttons["Move to Trash (Face ID)"].tap()
        wait(app.navigationBars["On your NAS"])

        app.tabBars.buttons["Trash"].tap()
        wait(app.buttons["Empty"])
        sleep(1)
        shot("08-trash")

        app.tabBars.buttons["Phones"].tap()
        wait(app.buttons["approve-button"])
        shot("09-phones-request")
        app.buttons["approve-button"].tap()
        wait(text("New iPhone"))
        sleep(1)
        shot("10-phones")
        app.buttons["add-phone"].tap()
        wait(text("Add a phone"))
        shot("11-add-phone")
    }

    func testJoiningFromAnotherPhone() {
        wait(app.buttons["demo-join"]).tap()
        wait(app.buttons["join-button"]).tap()
        wait(text("731905"))
        shot("12-join-waiting")
        // The mock approves on the third check (about 9 seconds).
        wait(app.tabBars.buttons["Backup"], 30)
    }

    func testRecoveringWithTheSheet() {
        wait(app.buttons["demo-recover"]).tap()
        wait(app.buttons["check-sheet"])
        shot("13-recover")
        app.buttons["check-sheet"].tap()
        wait(app.buttons["recover-button"])
        shot("14-recover-choose")
        app.buttons["recover-button"].tap()
        wait(text("Your recovery sheet"))
        shot("15-new-recovery-sheet")
    }
}
