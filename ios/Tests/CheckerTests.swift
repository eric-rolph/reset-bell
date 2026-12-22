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
        XCTAssertTrue(second.events[0].usable(at: now))
        XCTAssertFalse(second.events[0].usable(at: now.addingTimeInterval(5 * 86400)))

        let third = Checker(file: file) { _ in body }
        let again = await third.check(now: now)
        XCTAssertNil(again)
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

    func testDamagedFileStartsOver() throws {
        try Data("{ half".utf8).write(to: file)
        XCTAssertTrue(Checker(file: file) { _ in nil }.events.isEmpty)
    }
}
