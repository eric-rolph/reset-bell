import BackgroundTasks
import Foundation
import Observation
import UIKit
import UserNotifications

/// Downloads the feeds, keeps the history and shows notifications.
@MainActor @Observable
final class Checker {
    static let shared = Checker()
    nonisolated static let taskID = "io.github.eric-rolph.reset-bell.check"

    private(set) var events: [Core.Event] = []
    private(set) var lastCheck: Date?
    private(set) var working = 0
    private(set) var failed = false
    private(set) var checking = false
    var settings = Core.Settings() { didSet { save() } }

    private struct Saved: Codable {
        var state: String?
        var events: [Core.Event]
        var lastCheck: Date?
        var working: Int
        var settings: Core.Settings
    }

    private var state: String?
    private var loading = false
    /// The file exists but cannot be read, because the phone was restarted and not unlocked since.
    private var locked = false
    private let file: URL
    private let download: (URL) async -> String?
    private let unlocked: () -> Bool
    private var background = UIBackgroundTaskIdentifier.invalid

    init(
        file: URL = .applicationSupportDirectory.appending(path: "history.json"),
        download: ((URL) async -> String?)? = nil,
        unlocked: @escaping () -> Bool = { UIApplication.shared.isProtectedDataAvailable }
    ) {
        self.file = file
        self.unlocked = unlocked
        self.download = download ?? Self.download
        load()
    }

    private func load() {
        loading = true
        defer { loading = false }
        guard let data = try? Data(contentsOf: file) else {
            locked = FileManager.default.fileExists(atPath: file.path) && !unlocked()
            // Then it is broken. A new file would inherit what makes this one unreadable.
            if !locked { try? FileManager.default.removeItem(at: file) }
            return
        }
        locked = false
        // Damaged data only costs the history, which the next check restores.
        guard let saved = try? JSONDecoder().decode(Saved.self, from: data) else { return }
        state = saved.state
        events = saved.events
        lastCheck = saved.lastCheck
        working = saved.working
        settings = saved.settings
    }

    /// For coming back to the app, which also happens after every glance at Control Center.
    func checkIfDue(now: Date = .now) async {
        if !failed, let lastCheck, (0..<60).contains(now.timeIntervalSince(lastCheck)) { return }
        await check(now: now)
    }

    /// Returns the notification it showed, if any.
    @discardableResult
    func check(now: Date = .now) async -> Core.Message? {
        guard !checking else { return nil }
        // Without its history, every reset would look like the first run.
        if locked { load() }
        guard !locked else { return nil }
        checking = true
        stayAwake()
        defer {
            checking = false
            allowSleep()
        }

        let sources = Core.sources
        var feeds = [String?](repeating: nil, count: sources.count)
        await withTaskGroup(of: (Int, String?).self) { group in
            for (index, url) in sources.enumerated() {
                group.addTask { [download] in (index, await download(url)) }
            }
            for await (index, body) in group { feeds[index] = body }
        }
        let input = Core.Input(
            state: state, settings: settings, feeds: feeds, now: Int(now.timeIntervalSince1970))
        guard let output = Core.process(input), output.working > 0 else {
            failed = true
            return nil
        }
        failed = false
        state = output.state
        events = output.events
        working = output.working
        lastCheck = now
        save()
        if let message = output.notification { await show(message) }
        return output.notification
    }

    /// iOS freezes the app a few seconds after the user leaves it, which can be in the middle of a check.
    private func stayAwake() {
        background = UIApplication.shared.beginBackgroundTask { [weak self] in self?.allowSleep() }
    }

    private func allowSleep() {
        guard background != .invalid else { return }
        UIApplication.shared.endBackgroundTask(background)
        background = .invalid
    }

    private func save() {
        guard !loading, !locked else { return }
        let saved = Saved(
            state: state, events: events, lastCheck: lastCheck, working: working, settings: settings)
        try? FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        // Background checks also run while the phone is locked.
        try? JSONEncoder().encode(saved).write(
            to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    private func show(_ message: Core.Message) async {
        let content = UNMutableNotificationContent()
        content.title = message.title
        content.body = "\(message.body)\n\(message.footer)"
        content.threadIdentifier = message.tag
        if let url = message.url { content.userInfo = ["url": url] }
        if settings.sound { content.sound = .default }
        // The same identifier replaces the previous notification about this product.
        let request = UNNotificationRequest(identifier: message.tag, content: content, trigger: nil)
        try? await UNUserNotificationCenter.current().add(request)
    }

    /// One tracker that does not answer must not hold up the others for long.
    nonisolated private static let session = {
        let configuration = URLSessionConfiguration.default
        configuration.timeoutIntervalForRequest = 8
        configuration.timeoutIntervalForResource = 10
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        return URLSession(configuration: configuration)
    }()

    /// The same limit as in the core. A broken tracker may send without end.
    nonisolated private static let maxBytes = 256 * 1024

    nonisolated private static func download(_ url: URL) async -> String? {
        var request = URLRequest(url: url, cachePolicy: .reloadRevalidatingCacheData, timeoutInterval: 8)
        request.setValue("reset-bell-ios/1.0", forHTTPHeaderField: "User-Agent")
        // Otherwise iOS adds the languages of the phone, which are nobody's business.
        request.setValue("en", forHTTPHeaderField: "Accept-Language")
        guard let (bytes, response) = try? await session.bytes(for: request) else { return nil }
        defer { bytes.task.cancel() }
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        var data = Data()
        do {
            for try await byte in bytes {
                data.append(byte)
                if data.count > maxBytes { return nil }
            }
        } catch {
            return nil
        }
        return String(decoding: data, as: UTF8.self)
    }

    /// iOS decides when background checks really run, based on how the app is used.
    nonisolated static func scheduleNextCheck() {
        let request = BGAppRefreshTaskRequest(identifier: taskID)
        request.earliestBeginDate = .now.addingTimeInterval(15 * 60)
        try? BGTaskScheduler.shared.submit(request)
    }
}
