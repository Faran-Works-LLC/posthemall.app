import Foundation
import ImageIO
import UniformTypeIdentifiers

struct Problem: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

enum Platform: String, CaseIterable, Codable, Identifiable, Sendable {
    case x = "X", facebook = "Facebook", instagram = "Instagram", linkedin = "LinkedIn"
    var id: String { rawValue }
    var limit: Int {
        switch self {
        case .x: 280
        case .facebook: 63206
        case .instagram: 2200
        case .linkedin: 3000
        }
    }
    var kind: String {
        switch self {
        case .x: "X profile"
        case .facebook: "Facebook Page"
        case .instagram: "Business or Creator"
        case .linkedin: "Company Page or personal profile"
        }
    }
    var developerURL: URL {
        switch self {
        case .x: URL(string: "https://console.x.com/")!
        case .facebook: URL(string: "https://developers.facebook.com/tools/explorer/")!
        case .instagram: URL(string: "https://developers.facebook.com/apps/")!
        case .linkedin: URL(string: "https://www.linkedin.com/developers/tools/oauth")!
        }
    }
    var tokenHelp: String {
        switch self {
        case .x: "Use an OAuth 2.0 user token with tweet.read, users.read, tweet.write and media. An app-only bearer token cannot post."
        case .facebook: "Use a Page access token with pages_manage_posts and pages_read_engagement for a Page you manage. Personal profiles cannot publish through this API."
        case .instagram: "Choose Instagram API with Instagram Login. Generate an Instagram user token with instagram_business_basic and instagram_business_content_publish."
        case .linkedin: "Enable Share on LinkedIn and Sign In with LinkedIn using OpenID Connect. Generate a member token with openid, profile and w_member_social."
        }
    }

    func count(_ text: String) -> Int {
        self == .x ? XText.length(text) : text.utf16.count
    }
}

struct Profile: Codable, Equatable, Sendable {
    var id: String
    var name: String
    var handle: String?
    var organization: Bool?

    var identity: String { (organization == true ? "organization:" : "account:") + id }
}

struct Credential: Codable, Sendable {
    var token: String
    var clientID: String?
    var refresh: String?
    var expires: Date?
    var identity: String?
}

struct Photo: Sendable {
    let data: Data
    let remote: URL?
    let name: String
    let jpeg: Bool
    let ratio: Double
    static let maxBytes = 5_000_000

    init(data: Data, remote: URL? = nil, name: String) throws {
        guard data.count <= Self.maxBytes else { throw Problem("Choose an image under 5 MB.") }
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let type = CGImageSourceGetType(source) as String?,
              [UTType.jpeg.identifier, UTType.png.identifier].contains(type),
              let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = info[kCGImagePropertyPixelWidth] as? Double,
              let height = info[kCGImagePropertyPixelHeight] as? Double,
              width > 0, height > 0, width * height <= 50_000_000,
              CGImageSourceGetStatus(source) == .statusComplete else {
            throw Problem("Choose a valid JPEG or PNG image up to 50 megapixels.")
        }
        self.data = data
        self.remote = remote
        self.name = name
        self.jpeg = type == UTType.jpeg.identifier
        self.ratio = (info[kCGImagePropertyOrientation] as? Int ?? 1) >= 5 ? height / width : width / height
    }
}

struct Draft: Sendable {
    var text = ""
    var photo: Photo?
    var empty: Bool { text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && photo == nil }
    func issue(for network: Platform) -> String? {
        if network == .x && !XText.available { return "The X character counter could not load. Reinstall Post Them all." }
        if network.count(text) > network.limit { return "Shorten your post for \(network.rawValue) (\(network.limit) limit)." }
        if network == .instagram {
            guard let photo, photo.remote != nil, photo.jpeg else { return "Instagram needs a public JPEG. Use Image URL." }
            if !(0.8...1.91).contains(photo.ratio) { return "Use a 4:5 to 1.91:1 image for Instagram." }
        }
        return nil
    }
}

enum Outcome: Equatable, Sendable {
    case checking, sending, sent(String), confirmed, failed(String), unknown, held
    var isUnknown: Bool { self == .unknown }
    var isFailed: Bool { if case .failed = self { return true }; return false }
    var wasSent: Bool { if case .sent = self { return true }; return self == .confirmed }
}
