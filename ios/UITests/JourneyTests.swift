import XCTest

final class JourneyTests: XCTestCase {
    override func setUp() { continueAfterFailure = false }

    private func shot(_ name: String) {
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    /// Permission, a new reset, the banner: what a user goes through.
    func testANewResetShowsABanner() {
        let app = XCUIApplication()
        app.launchEnvironment["UI_TEST_FEEDS"] = "1"
        app.launch()
        let turnOn = app.buttons["Turn on notifications"]
        XCTAssertTrue(turnOn.waitForExistence(timeout: 20))
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        XCTAssertFalse(springboard.alerts.firstMatch.exists, "must not ask before the tap")
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'Checked'")).firstMatch.waitForExistence(timeout: 20))
        turnOn.tap()
        let allow = springboard.buttons["Allow"]
        XCTAssertTrue(allow.waitForExistence(timeout: 10))
        allow.tap()
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 10))

        // Coming back to the app checks again, and this time there is a new reset.
        XCUIDevice.shared.press(.home)
        app.activate()
        let banner = springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Codex limits reset'")).firstMatch
        XCTAssertTrue(banner.waitForExistence(timeout: 15))
        shot("banner")
    }

    /// The real trackers, for the store pictures.
    func testLiveScreens() {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'trackers'")).firstMatch.waitForExistence(timeout: 40))
        shot("1-latest")
        app.tabBars.buttons["History"].tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'limits reset'")).firstMatch.waitForExistence(timeout: 10))
        shot("2-history")
        app.tabBars.buttons["Settings"].tap()
        XCTAssertTrue(app.switches["Play a sound"].waitForExistence(timeout: 10))
        shot("3-settings")
    }
}
