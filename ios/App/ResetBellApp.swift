import SwiftUI
import UserNotifications

@main
struct ResetBellApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate
    @Environment(\.scenePhase) private var phase
    @State private var checker = Checker.launched()

    var body: some Scene {
        WindowGroup {
            RootView().environment(checker)
        }
        .onChange(of: phase) { _, phase in
            switch phase {
            case .active: Task { await checker.checkIfDue() }
            case .background: Checker.scheduleNextCheck()
            default: break
            }
        }
        .backgroundTask(.appRefresh(Checker.taskID)) {
            Checker.scheduleNextCheck()
            await Checker.shared.check()
        }
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
    ) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        return true
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions { [.banner, .list, .sound] }

    /// Opens the announcement.
    @MainActor
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        guard let text = response.notification.request.content.userInfo["url"] as? String,
              let url = URL(string: text), url.scheme == "https"
        else { return }
        await UIApplication.shared.open(url)
    }
}

extension Checker {
    @MainActor static func launched() -> Checker {
        #if DEBUG
        if ProcessInfo.processInfo.environment["UI_TEST_FEEDS"] != nil { return .forUITests }
        #endif
        return shared
    }

    /// Whether the user turned off what background checks need. In Low Power Mode iOS turns it off for
    /// a while by itself, which is not worth mentioning.
    @MainActor static var refreshIsOff: Bool {
        #if DEBUG
        if ProcessInfo.processInfo.environment["UI_TEST_REFRESH_OFF"] != nil { return true }
        #endif
        return UIApplication.shared.backgroundRefreshStatus == .denied && !ProcessInfo.processInfo.isLowPowerModeEnabled
    }

    #if DEBUG
    /// Two made-up resets: one on record, and a new one that the second check finds.
    @MainActor static let forUITests: Checker = {
        let file = URL.temporaryDirectory.appending(path: "ui-test.json")
        try? FileManager.default.removeItem(at: file)
        let calls = Calls()
        return Checker(file: file) { url in
            guard url == Core.sources.first else { return nil }
            let first = await calls.next() == 1
            let format = DateFormatter()
            format.locale = Locale(identifier: "en_US_POSIX")
            format.dateFormat = "EEE, dd MMM yyyy HH:mm:ss Z"
            let date = format.string(from: .now.addingTimeInterval(first ? -5 * 86400 : -60))
            return """
            <rss><channel><item><title>Codex Full Reset</title><category>OpenAI Codex</category>\
            <link>https://x.com/a/status/\(first ? 1 : 2)</link><pubDate>\(date)</pubDate>\
            <description>Example announcement.</description></item></channel></rss>
            """
        }
    }()

    private actor Calls {
        private var count = 0
        func next() -> Int { count += 1; return count }
    }
    #endif
}
