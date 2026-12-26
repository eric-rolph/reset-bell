import Foundation

/// Swift's view of the shared Rust core, which decides what is a new reset and what to say.
enum Core {
    struct Settings: Codable, Equatable {
        var claude = true
        var codex = true
        var antigravity = true
        var announced = true
        var limitChanges = true
        var sound = false

        enum CodingKeys: String, CodingKey {
            case claude, codex, antigravity, announced, sound
            case limitChanges = "limit_changes"
        }
    }

    struct Input: Encodable {
        var state: String?
        var settings: Settings
        var feeds: [String?]
        var now: Int
    }

    struct Output: Decodable {
        var state: String
        var working: Int
        var total: Int
        var notification: Message?
        var events: [Event]
    }

    struct Message: Decodable {
        var title: String
        var body: String
        var footer: String
        var url: String?
        var tag: String
    }

    struct Event: Codable, Identifiable, Hashable {
        enum Kind: String, Codable {
            case reset, saved, announced
            case limitChange = "limit_change"
        }
        var provider: String
        var kind: Kind
        var headline: String
        var text: String
        var scope: String?
        var part: String?
        var source: String
        var url: String?
        var date: Date
        var usableUntil: Date?
        var somePlans: Bool?
        var listedUntil: Date?

        var id: String { "\(provider) \(kind.rawValue) \(date.timeIntervalSince1970)" }
        var link: URL? { url.flatMap(URL.init(string:)) }
        /// Whether it is a saved reset that the user may still have.
        func listed(at now: Date) -> Bool { (listedUntil ?? .distantPast) > now }
    }

    static let sources: [URL] = {
        guard let text = take(reset_bell_sources()),
              let urls = try? JSONDecoder().decode([String].self, from: Data(text.utf8))
        else { return [] }
        return urls.compactMap(URL.init(string:))
    }()

    static func process(_ input: Input) -> Output? {
        let encoder = JSONEncoder()
        guard let json = try? encoder.encode(input),
              let output = take(reset_bell_process(String(decoding: json, as: UTF8.self)))
        else { return nil }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .secondsSince1970
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try? decoder.decode(Output.self, from: Data(output.utf8))
    }

    private static func take(_ text: UnsafeMutablePointer<CChar>?) -> String? {
        guard let text else { return nil }
        defer { reset_bell_free(text) }
        return String(cString: text)
    }
}
