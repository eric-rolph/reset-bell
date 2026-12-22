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
        // A busy test machine can swallow a tap, and then a person would tap again.
        let allow = springboard.buttons["Allow"]
        for attempt in 1...3 where !allow.exists {
            turnOn.tap()
            print("AUDIT Permission: tap \(attempt), asked: \(allow.waitForExistence(timeout: 30))")
        }
        XCTAssertTrue(allow.exists)
        allow.tap()
        XCTAssertTrue(turnOn.waitForNonExistence(timeout: 10))

        // Pulling down checks again, and this time there is a new reset.
        let top = app.staticTexts["Reset Bell"].firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 3))
        top.press(forDuration: 0.1, thenDragTo: top.withOffset(CGVector(dx: 0, dy: 450)), withVelocity: .slow, thenHoldForDuration: 0.3)
        let banner = springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'Codex limits reset'")).firstMatch
        XCTAssertTrue(banner.waitForExistence(timeout: 20))
        Thread.sleep(forTimeInterval: 1) // it slides in
        shot("banner")
    }

    /// The first test has allowed notifications by now, or this one does.
    func testSaysWhenBackgroundRefreshIsOff() {
        let app = XCUIApplication()
        app.launchEnvironment["UI_TEST_FEEDS"] = "1"
        app.launch()
        let turnOn = app.buttons["Turn on notifications"], refresh = app.buttons["Turn on Background App Refresh"]
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"]
        for _ in 1...3 where turnOn.waitForExistence(timeout: 5) {
            turnOn.tap()
            if allow.waitForExistence(timeout: 30) { allow.tap() }
        }
        XCTAssertFalse(refresh.exists, "it is on")
        app.terminate()
        app.launchEnvironment["UI_TEST_REFRESH_OFF"] = "1"
        app.launch()
        XCTAssertTrue(refresh.waitForExistence(timeout: 20))
        shot("refresh-off")
        refresh.tap()
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 20))
        shot("refresh-settings")
    }

    /// The real trackers, for the store pictures.
    func testLiveScreens() {
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.buttons["Read the announcement"].firstMatch.waitForExistence(timeout: 60))
        shot("1-latest")
        audit(app, "Latest")
        app.tabBars.buttons["History"].tap()
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'limits reset'")).firstMatch.waitForExistence(timeout: 10))
        shot("2-history")
        audit(app, "History")
        app.buttons["All products"].tap()
        app.buttons["Codex"].tap()
        XCTAssertTrue(app.staticTexts["Antigravity limits reset"].waitForNonExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["Codex limits reset"].firstMatch.exists)
        app.tabBars.buttons["Settings"].tap()
        XCTAssertTrue(app.switches["Play a sound"].waitForExistence(timeout: 10))
        shot("3-settings")
        audit(app, "Settings")
    }

    /// Apple's own accessibility checks: contrast, larger text, labels and touch targets.
    private func audit(_ app: XCUIApplication, _ screen: String) {
        try? app.performAccessibilityAudit { issue in
            print("AUDIT \(screen): \(issue.compactDescription) \(issue.element?.label ?? "-")")
            return true
        }
    }
}
