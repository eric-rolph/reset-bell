import SwiftUI
import UserNotifications

extension Color {
    /// For less important text. The system's own secondary color is hard to read when small.
    static let quiet = Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: 0.7) : UIColor(white: 0, alpha: 0.62) })
}

extension Date {
    /// Beyond a few days a date, because iOS counts weeks by the calendar: "2 weeks ago" can be 8 days.
    func ago(at now: Date = .now) -> String {
        let past = now.timeIntervalSince(self)
        if past < 60 { return "just now" }
        if past < 6 * 86400 { return formatted(.relative(presentation: .named)) }
        let day = Date.FormatStyle.dateTime.month(.wide).day()
        return formatted(Calendar.current.isDate(self, equalTo: now, toGranularity: .year) ? day : day.year())
    }
}

struct RootView: View {
    var body: some View {
        TabView {
            LatestView().tabItem { Label("Latest", systemImage: "bell") }
            HistoryView().tabItem { Label("History", systemImage: "clock") }
            SettingsView().tabItem { Label("Settings", systemImage: "gearshape") }
        }
        .tint(Color("AccentColor"))
    }
}

let products = ["Claude Code", "Codex", "Antigravity"]

struct LatestView: View {
    @Environment(Checker.self) private var checker

    var body: some View {
        NavigationStack {
            // Keeps "3 hours ago" and expired saved resets current while the app stays open.
            TimelineView(.everyMinute) { timeline in
                List {
                    NotificationPrompt()
                    ForEach(products, id: \.self) { product in
                        Section { ProductCard(product: product, now: timeline.date) }
                    }
                    Section {} footer: { Text(status(timeline.date)).foregroundStyle(Color.quiet) }
                }
            }
            .navigationTitle("Reset Bell")
            .refreshable { await checker.check() }
        }
    }

    private func status(_ now: Date) -> String {
        if checker.failed { return "No tracker could be reached. Pull down to try again." }
        guard let last = checker.lastCheck else { return "Checking…" }
        return "Checked \(last.ago(at: now)) with \(checker.working) of \(Core.sources.count) trackers. Pull down to check again."
    }
}

struct ProductCard: View {
    @Environment(Checker.self) private var checker
    let product: String
    let now: Date

    var body: some View {
        let mine = checker.events.filter { $0.provider == product }
        let latest = mine.first { $0.kind == .reset || $0.kind == .saved }
        VStack(alignment: .leading, spacing: 4) {
            Text(product).font(.subheadline).foregroundStyle(Color.quiet)
            if let latest {
                Text(latest.date.ago(at: now)).font(.title.weight(.semibold))
                Text(latest.kind == .saved ? "Last reset, one to use when you like" : "Last reset")
                    .font(.footnote).foregroundStyle(Color.quiet)
            } else {
                Text("No reset on record").font(.title3)
            }
        }
        .accessibilityElement(children: .combine)
        .padding(.vertical, 4)

        // A promise is only of interest until the reset lands.
        if let promise = mine.first, promise.kind == .announced, now.timeIntervalSince(promise.date) < 3 * 86400 {
            EventLink(event: promise) { Label("A reset is on the way", systemImage: "hourglass") }
        }
        let saved = mine.filter { $0.listed(at: now) }
            .sorted { ($0.listedUntil ?? .distantPast) < ($1.listedUntil ?? .distantPast) }
        ForEach(saved) { event in
            EventLink(event: event) {
                Label { SavedReset(event: event) } icon: { Image(systemName: "gift") }
            }
        }
        if let link = latest?.link {
            Link(destination: link) { Label("Read the announcement", systemImage: "arrow.up.right") }
        }
    }
}

struct SavedReset: View {
    let event: Core.Event

    var body: some View {
        let name = event.part.map { "Saved \($0) reset" } ?? "Saved reset"
        VStack(alignment: .leading) {
            if let until = event.usableUntil {
                let what = event.somePlans == true ? "some plans until" : "use it by"
                Text("\(name): \(what) \(until.formatted(date: .abbreviated, time: .shortened))")
            } else {
                Text("\(name) from \(event.date.formatted(date: .abbreviated, time: .omitted))")
            }
            Group {
                if let scope = event.scope { Text("For \(scope)") }
                if event.usableUntil == nil { Text("See your usage settings for the deadline") }
            }
            .font(.footnote).foregroundStyle(Color.quiet)
        }
    }
}

struct EventLink<Content: View>: View {
    let event: Core.Event
    @ViewBuilder let label: Content

    var body: some View {
        if let link = event.link { Link(destination: link) { label } } else { label }
    }
}

struct HistoryView: View {
    @Environment(Checker.self) private var checker
    @State private var product: String?

    var body: some View {
        NavigationStack {
            let shown = checker.events.filter { product == nil || $0.provider == product }
            List(shown) { event in
                EventLink(event: event) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(event.headline).font(.headline)
                        Text(event.date.formatted(date: .abbreviated, time: .shortened))
                            .font(.subheadline).foregroundStyle(Color.quiet)
                        if let scope = event.scope { Text("For \(scope)").font(.subheadline) }
                        if !event.text.isEmpty { Text(event.text).font(.subheadline).lineLimit(4) }
                        Text("via \(event.source)").font(.caption).foregroundStyle(Color.quiet)
                    }
                }
                // Without this a link shows all of its text in the accent color.
                .buttonStyle(.plain)
            }
            .overlay { if shown.isEmpty { ContentUnavailableView("No resets yet", systemImage: "clock") } }
            .navigationTitle("History")
            .toolbar {
                Menu {
                    Picker("Product", selection: $product) {
                        Text("All products").tag(String?.none)
                        ForEach(products, id: \.self) { Text($0).tag(String?.some($0)) }
                    }
                } label: {
                    Label(product ?? "All products", systemImage: "line.3.horizontal.decrease")
                }
            }
        }
    }
}

struct SettingsView: View {
    @Environment(Checker.self) private var checker

    var body: some View {
        @Bindable var checker = checker
        NavigationStack {
            Form {
                NotificationPrompt()
                Section("Notify me about") {
                    Toggle("Claude Code", isOn: $checker.settings.claude)
                    Toggle("Codex", isOn: $checker.settings.codex)
                    Toggle("Antigravity", isOn: $checker.settings.antigravity)
                    Toggle("Resets announced in advance", isOn: $checker.settings.announced)
                    Toggle("Limit & promo updates", isOn: $checker.settings.limitChanges)
                }
                Section {
                    Toggle("Play a sound", isOn: $checker.settings.sound)
                } footer: {
                    Text("iOS decides when apps may check in the background, usually a few times a day for apps you open regularly. A notification can therefore arrive hours after a reset. Opening the app checks at once.")
                        .foregroundStyle(Color.quiet)
                }
                Section {
                    ForEach(Core.sources, id: \.self) { source in
                        if let host = source.host(), let home = URL(string: "https://\(host)/") { Link(host, destination: home) }
                    }
                } header: { Text("Where the news comes from") } footer: {
                    Text("Independent trackers do most of the work. Reset Bell is not affiliated with them, or with Anthropic, OpenAI or Google.")
                        .foregroundStyle(Color.quiet)
                }
                Section {
                    Link("Privacy policy", destination: URL(string: "https://github.com/eric-rolph/reset-bell/blob/main/PRIVACY.md")!)
                    Link("Source code and help", destination: URL(string: "https://github.com/eric-rolph/reset-bell")!)
                    Link("Open-source licenses", destination: URL(string: "https://github.com/eric-rolph/reset-bell/blob/main/THIRD-PARTY-LICENSES.txt")!)
                }
            }
            .toggleStyle(SwitchToggleStyle(tint: .green))
            .navigationTitle("Settings")
        }
    }
}

/// Asks for permission only when tapped, and disappears once notifications can arrive.
struct NotificationPrompt: View {
    @Environment(\.scenePhase) private var phase
    @Environment(\.openURL) private var openURL
    @State private var status: UNAuthorizationStatus?
    @State private var refreshIsOff = false

    var body: some View {
        Group {
            switch status {
            case .notDetermined:
                Section {
                    Button("Turn on notifications", systemImage: "bell.badge") {
                        Task {
                            _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])
                            await refresh()
                        }
                    }
                }
            case .denied:
                Section {
                    Button("Allow notifications in Settings", systemImage: "bell.slash") {
                        if let url = URL(string: UIApplication.openNotificationSettingsURLString) { openURL(url) }
                    }
                }
            case .authorized where refreshIsOff:
                Section {
                    Button("Turn on Background App Refresh", systemImage: "arrow.clockwise") {
                        if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                    }
                } footer: {
                    Text("It is off, so Reset Bell can only notify you while it is open. If the switch is gray, first turn it on in Settings > General > Background App Refresh.")
                        .foregroundStyle(Color.quiet)
                }
            default: EmptyView()
            }
        }
        .task { await refresh() }
        .onChange(of: phase) { Task { await refresh() } }
    }

    private func refresh() async {
        refreshIsOff = Checker.refreshIsOff
        status = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
    }
}
