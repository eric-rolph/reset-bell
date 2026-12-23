import XCTest
@testable import ResetBell

@MainActor
final class CheckerTests: XCTestCase {
    private let file = URL.temporaryDirectory.appending(path: "\(UUID()).json")
    override func tearDown() { try? FileManager.default.removeItem(at: file) }

    private func feed(_ id: Int, _ date: String) -> String {
        """
        <rss><channel><item><title>Claude Banked Reset</title><category>Claude Code</category>\
        <link>https://x.com/a/status/\(id)</link><pubDate>\(date)</pubDate>\
        <description>Enjoy 🚀 “it”.\n\nScope: Claude Max plans · Usable until: 2026-12-25T07:59:00.000Z</description></item></channel></rss>
        """
    }

    func testSources() {
        XCTAssertEqual(Core.sources.count, 5)
        XCTAssertTrue(Core.sources.allSatisfy { $0.scheme == "https" })
    }

    func testNewResetIsNotifiedOnceAndSurvivesARestart() async throws {
        let now = Date(timeIntervalSince1970: 1_797_854_400)
        var body = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT")
        let first = Checker(file: file) { [self] _ in _ = self; return body }
        let silent = await first.check(now: now)
        XCTAssertNil(silent, "the first check only records")

        body = feed(2, "Mon, 21 Dec 2026 11:00:00 GMT")
        let second = Checker(file: file) { _ in body }
        XCTAssertEqual(second.events.count, 1, "loaded from disk")
        let message = await second.check(now: now)
        XCTAssertEqual(message?.title, "Claude Code: saved reset available")
        let local = DateFormatter()
        local.locale = Locale(identifier: "en_US_POSIX")
        local.dateFormat = "MMM d, h:mm a"
        let until = local.string(from: Date(timeIntervalSince1970: 1_798_185_540))
        XCTAssertEqual(message?.body, "For Claude Max plans. Use it by \(until). Enjoy 🚀 “it”.")
        XCTAssertTrue(second.events[0].listed(at: now))
        XCTAssertFalse(second.events[0].listed(at: now.addingTimeInterval(5 * 86400)))

        let third = Checker(file: file) { _ in body }
        let again = await third.check(now: now)
        XCTAssertNil(again)
    }

    func testASavedResetWithoutADeadlineIsListedForAMonth() async {
        let now = Date(timeIntervalSince1970: 1_797_854_400)
        let body = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT")
            .replacingOccurrences(of: " · Usable until: 2026-12-25T07:59:00.000Z", with: "")
            .replacingOccurrences(of: "Banked", with: "Banked Fable-only")
        let checker = Checker(file: file) { _ in body }
        await checker.check(now: now)
        let event = Checker(file: file) { _ in nil }.events[0]
        XCTAssertEqual(event.part, "Fable")
        XCTAssertEqual(event.scope, "Claude Max plans")
        XCTAssertNil(event.usableUntil)
        XCTAssertTrue(event.listed(at: now.addingTimeInterval(23 * 86400)))
        XCTAssertFalse(event.listed(at: now.addingTimeInterval(25 * 86400)))
    }

    /// Version 1.0.1 did not know these two fields yet.
    func testHistoryFromAnOlderVersionIsKept() async throws {
        let now = Date(timeIntervalSince1970: 1_797_854_400)
        let body = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT")
        let checker = Checker(file: file) { _ in body }
        await checker.check(now: now)
        var json = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as! [String: Any]
        var events = json["events"] as! [[String: Any]]
        XCTAssertNotNil(events[0].removeValue(forKey: "listedUntil"))
        events[0].removeValue(forKey: "part")
        json["events"] = events
        try JSONSerialization.data(withJSONObject: json).write(to: file)
        let updated = Checker(file: file) { _ in body }
        XCTAssertEqual(updated.events.count, 1)
        let message = await updated.check(now: now)
        XCTAssertNil(message)
        XCTAssertTrue(updated.events[0].listed(at: now))
    }

    func testOfflineKeepsWhatIsKnown() async {
        var body: String? = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT")
        let checker = Checker(file: file) { _ in body }
        await checker.check()
        body = nil
        await checker.check()
        XCTAssertTrue(checker.failed)
        XCTAssertEqual(checker.events.count, 1)
    }

    func testMutingAProduct() async {
        let now = Date(timeIntervalSince1970: 1_797_854_400)
        var body = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT")
        let checker = Checker(file: file) { _ in body }
        await checker.check(now: now)
        checker.settings.claude = false
        XCTAssertFalse(Checker(file: file) { _ in nil }.settings.claude, "saved at once")
        body = feed(2, "Mon, 21 Dec 2026 11:00:00 GMT")
        let message = await checker.check(now: now)
        XCTAssertNil(message)
        XCTAssertEqual(checker.events.count, 2)
    }

    func testComingBackSoonDoesNotCheckAgain() async {
        let calls = Counter()
        let body = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT")
        let checker = Checker(file: file) { _ in await calls.add(); return body }
        let now = Date(timeIntervalSince1970: 1_797_854_400)
        await checker.checkIfDue(now: now)
        await checker.checkIfDue(now: now.addingTimeInterval(59))
        var count = await calls.count
        XCTAssertEqual(count, 5, "one check")
        await checker.checkIfDue(now: now.addingTimeInterval(61))
        count = await calls.count
        XCTAssertEqual(count, 10)
    }

    private actor Counter {
        private(set) var count = 0
        func add() { count += 1 }
    }

    /// After a restart nothing can be read until the phone is unlocked for the first time.
    func testALockedPhoneIsNotAFirstRun() async throws {
        let now = Date(timeIntervalSince1970: 1_797_854_400)
        let known = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT"), new = feed(2, "Mon, 21 Dec 2026 11:00:00 GMT")
        let before = Checker(file: file) { _ in known }
        await before.check(now: now)
        before.settings.sound = true

        let permissions = { (mode: Int) in
            try FileManager.default.setAttributes([.posixPermissions: mode], ofItemAtPath: self.file.path)
        }
        try permissions(0)
        var unlocked = false
        let checker = Checker(file: file, download: { _ in new }, unlocked: { unlocked })
        let early = await checker.check(now: now)
        XCTAssertNil(early)
        XCTAssertTrue(checker.events.isEmpty, "nothing is recorded, so nothing gets lost")

        try permissions(0o600)
        unlocked = true
        let message = await checker.check(now: now)
        XCTAssertEqual(message?.title, "Claude Code: saved reset available")
        XCTAssertTrue(checker.settings.sound)
        XCTAssertTrue(Checker(file: file) { _ in nil }.settings.sound)
    }

    /// A file that stays unreadable on an unlocked phone must not stop the app for ever.
    func testAnUnreadableFileOnAnUnlockedPhoneStartsOver() async throws {
        try Data("{}".utf8).write(to: file)
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: file.path)
        let body = feed(1, "Mon, 14 Dec 2026 12:00:00 GMT")
        let checker = Checker(file: file, download: { _ in body }, unlocked: { true })
        await checker.check()
        XCTAssertEqual(checker.events.count, 1)
        XCTAssertEqual(Checker(file: file) { _ in nil }.events.count, 1, "saved again")
    }

    func testTimesInWords() {
        let now = Date.now
        func ago(_ days: Double) -> String { now.addingTimeInterval(-days * 86400).ago(at: now) }
        XCTAssertEqual(ago(0), "just now")
        XCTAssertEqual(ago(-0.005), "just now", "a tracker's clock may be ahead")
        XCTAssertEqual(ago(0.125), "3 hours ago")
        // By the calendar, because a day with a change of the clocks does not have 24 hours.
        XCTAssertEqual(Calendar.current.date(byAdding: .day, value: -3, to: now)!.ago(at: now), "3 days ago")
        for days in 6...40 {
            let text = ago(Double(days))
            XCTAssertFalse(text.contains("ago") || text.contains("last"), "\(days) days: \(text)")
        }
        XCTAssertTrue(ago(400).contains(", 20"), "with the year: \(ago(400))")
    }

    func testDamagedFileStartsOver() throws {
        try Data("{ half".utf8).write(to: file)
        XCTAssertTrue(Checker(file: file) { _ in nil }.events.isEmpty)
    }
}
