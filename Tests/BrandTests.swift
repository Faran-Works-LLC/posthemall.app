import SwiftUI

final class MemoryVault: CredentialStore, @unchecked Sendable {
    private var items: [String: Credential] = [:]
    private let lock = NSLock()

    func save(_ credential: Credential, for channel: Channel) throws {
        lock.withLock { items[channel.key] = credential }
    }

    func read(_ channel: Channel) throws -> Credential {
        guard let auth = lock.withLock({ items[channel.key] }) else { throw Problem("No token") }
        return auth
    }

    func remove(_ channel: Channel) throws {
        lock.withLock { items[channel.key] = nil }
    }
}

actor MockAPI: Transport {
    var requests: [URLRequest] = []
    var failOnce = true

    enum Fault: Sendable {
        case timeout, missingID, http(Int), wrongAccount
    }
    private var faults: [String: Fault] = [:]

    func simulate(_ fault: Fault, path: String) {
        faults[path] = fault
    }

    func drain() -> [URLRequest] {
        defer { requests.removeAll() }
        return requests
    }

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        requests.append(request)
        let url = request.url!
        let path = url.path
        var result: JSON = [:]
        var status = 200
        var headers: [String: String] = [:]
        let token = request.value(forHTTPHeaderField: "Authorization")?.dropFirst(7) ?? ""
        let account = token == "old" ? "old" : String(token.prefix(1)) + "00"
        switch path {
        case "/2/users/me": result = ["data": ["id": account, "name": "Example", "username": "example"]]
        case let path where path.hasSuffix("/me"):
            if url.host == "graph.facebook.com" {
                result = ["id": account, "name": "Example", "category": "Example"]
            } else {
                result = ["user_id": account, "username": "example"]
            }
        case "/v2/userinfo": result = ["sub": "me", "name": "Personal"]
        case let path where path.hasPrefix("/rest/organizations/"):
            result = ["id": url.lastPathComponent, "localizedName": "Org"]

        case "/2/oauth2/token":
            result = ["access_token": "2-X-new", "expires_in": 600, "refresh_token": "next"]
        case "/2/media/upload", "/2/tweets": result = ["data": ["id": "tweet"]]
        case "/rest/images": result = ["value": ["image": "urn:li:image:test", "uploadUrl": "https://www.linkedin.com/dms-uploads/test"]]
        case "/dms-uploads/test": precondition(request.httpMethod == "PUT")
        case let path where path.hasPrefix("/rest/images/"): result = ["status": "AVAILABLE"]
        case "/rest/posts", "/v2/ugcPosts":
            status = 201
            headers["x-restli-id"] = "urn:li:share:111"
        case let path where path.hasSuffix("/photos") || path.hasSuffix("/feed"):
            if failOnce { status = 401; failOnce = false } else { result = ["id": "page-post"] }
        case let path where path.hasSuffix("/media"): result = ["id": "container"]
        case let path where path.hasSuffix("/container"): result = ["status_code": "FINISHED"]
        case let path where path.hasSuffix("/media_publish"): result = ["id": "ig-post"]
        default: fatalError("Unexpected request \(path)")
        }
        if let fault = faults.removeValue(forKey: path) {
            headers = [:]
            switch fault {
            case .timeout: throw URLError(.timedOut)
            case .missingID: result = [:]; status = 201
            case .http(let code): result = [:]; status = code
            case .wrongAccount: result = ["data": ["id": "other", "name": "Other", "username": "other"]]
            }
        }
        return try (JSONSerialization.data(withJSONObject: result), HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: headers)!)
    }
}

@main
struct BrandTests {
    @MainActor
    static func main() async throws {
        let suite = "post-them-all.tests." + UUID().uuidString
        let prefs = UserDefaults(suiteName: suite)!
        defer { prefs.removePersistentDomain(forName: suite) }
        let vault = MemoryVault()
        let api = MockAPI()
        let client = Client(api)
        let legacy = Profile(id: "old", name: "Existing X")
        prefs.set(try JSONEncoder().encode([Platform.x: legacy]), forKey: "profiles")
        let first = Store(defaults: prefs, vault: vault, client: client)
        precondition(first.brands.count == 4 && first.profiles[.x] == legacy)
        precondition(first.brands.dropFirst().allSatisfy { $0.profiles.isEmpty })
        let original = Channel(brandID: first.brand.id, platform: .x)
        precondition(original.key == "X")
        try vault.save(Credential(token: "old"), for: original)
        first.selected = [.x]
        first.draft.text = "Old draft"
        first.publish()
        await waitForResults(first)
        precondition(first.outcomes[.x]?.wasSent == true)
        first.finish()
        _ = await api.drain()
        print("PASS Legacy credentials belong only to Brand 1")

        let names = ["Grove", "Orbit", "Harbor", "Flint"]
        try first.rename(names)
        do { try first.rename(["Grove", " grove ", "Other", "Flint"]); fatalError() } catch {}
        let page = try await client.verify(.linkedin, Credential(token: "admin"), organization: "300")
        precondition(page.organization == true && page.id == "300")
        _ = await api.drain()

        var keys = Set<String>()
        for index in 0..<4 {
            first.switchBrand(to: index)
            for p in Platform.allCases {
                let profile = Profile(id: "\(index)00", name: "\(names[index]) \(p.rawValue)", organization: p == .linkedin ? true : nil)
                var auth = Credential(token: "\(index)-\(p.rawValue)")
                if index == 2 && p == .x {
                    auth.clientID = "client"
                    auth.refresh = "refresh"
                    auth.expires = .distantPast
                }
                try first.connect(p, brandID: first.brand.id, credential: auth, profile: profile)
                keys.insert(Channel(brandID: first.brand.id, platform: p).key)
            }
        }
        precondition(keys.count == 16)
        let store = Store(defaults: prefs, vault: vault, client: client)
        precondition(store.brands.map(\.name) == names && store.activeIndex == 3)
        precondition(store.brands.allSatisfy { $0.profiles.count == 4 })
        do {
            try store.connect(.x, brandID: store.brand.id, credential: Credential(token: "wrong"), profile: store.brands[0].profiles[.x])
            fatalError("Duplicate should fail")
        } catch {}
        do {
            try store.connect(.x, brandID: store.brands[1].id, credential: nil, profile: nil)
            fatalError("Stale sign-in should fail")
        } catch {}
        print("PASS 16 unique channel keys, saved groups, duplicate and stale account rejection")

        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 32, pixelsHigh: 32, bitsPerSample: 8, samplesPerPixel: 3, hasAlpha: false, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        let bytes = bitmap.representation(using: .jpeg, properties: [:])!
        let photo = try Photo(data: bytes, remote: URL(string: "https://example.org/sample.jpg"), name: "sample.jpg")
        store.draft = Draft(text: "Flint draft", photo: photo)
        store.toggle(.x)
        store.preview = .instagram
        store.switchBrand(to: 1)
        precondition(store.draft.empty && store.selected.count == 4 && store.preview == .x)
        store.draft.text = "Orbit draft"
        precondition(!store.ready)
        store.switchBrand(to: 3)
        precondition(store.draft.text == "Flint draft" && store.draft.photo != nil && !store.selected.contains(.x) && store.preview == .instagram)
        store.toggle(.x)
        print("PASS Draft, image, channel selection and preview isolation")

        for index in [2, 0, 1, 3] {
            store.switchBrand(to: index)
            store.draft = Draft(text: names[index], photo: photo)
            precondition(store.ready && store.selected.count == 4)
            store.publish()
            store.switchBrand(to: (index + 1) % 4)
            precondition(store.activeIndex == index)
            await waitForResults(store)
            let requests = await api.drain()
            precondition(requests.filter { isVerification($0) }.count == 4)
            let sent = requests.filter { !isVerification($0) }
            precondition(sent.count == (index == 2 ? 11 : 10))
            for req in sent where req.url!.path != "/2/oauth2/token" {
                let token = req.value(forHTTPHeaderField: "Authorization")!
                precondition(token.hasPrefix("Bearer \(index)-"))
                switch req.url!.host {
                case "graph.facebook.com", "graph.instagram.com":
                    precondition(req.url!.path.contains("/\(index)00/") || req.url!.path.hasSuffix("/container"))
                case "api.linkedin.com":
                    precondition(req.value(forHTTPHeaderField: "LinkedIn-Version") != nil)
                    if req.httpMethod == "POST" {
                        let body = String(decoding: req.httpBody!, as: UTF8.self)
                        precondition(body.contains("urn:li:organization:\(index)00"))
                    }
                case "api.x.com":
                    if index == 2 { precondition(token == "Bearer 2-X-new") }
                default: precondition(req.url!.host == "www.linkedin.com")
                }
            }
            if index == 2 {
                precondition(store.failures == [.facebook])
                store.publish(retrying: true)
                await waitForResults(store)
                let retry = await api.drain().filter { !isVerification($0) }
                precondition(retry.count == 1 && retry.first?.url?.host == "graph.facebook.com")
                let refreshed = try vault.read(Channel(brandID: store.brand.id, platform: .x))
                let unchanged = try vault.read(original)
                precondition(refreshed.token == "2-X-new" && unchanged.token == "0-X")
            }
            precondition(store.outcomes.count == 4 && store.failures.isEmpty)
            store.finish()
            precondition(store.draft.empty && store.selected.count == 4)
        }
        print("PASS Four-channel routing for all four brands, Page upload, scoped refresh and retry")

        let current = store.brand.id
        try store.connect(.x, brandID: current, credential: nil, profile: nil)
        precondition(store.missing == [.x] && !store.ready)
        store.switchBrand(to: 0)
        precondition(store.profiles.count == 4)
        store.selected = [.linkedin]
        try store.connect(.linkedin, brandID: store.brand.id, credential: Credential(token: "member"), profile: Profile(id: "me", name: "Personal"))
        store.draft.text = "Personal post"
        store.publish()
        await waitForResults(store)
        let personal = await api.drain().filter { !isVerification($0) }
        precondition(personal.count == 1 && personal.first?.url?.path == "/v2/ugcPosts")
        store.finish()
        print("PASS Disconnect isolation and optional personal LinkedIn routing")

        try await testPublishingSafety()
        try testRecovery()
        testCallback()
        try await testInstagram(photo: photo)
        try await testXRenewal()
        testXLength()
        if CommandLine.arguments.contains("--render") {
            _ = NSApplication.shared
            let view = NSHostingView(rootView: Workspace(store: store).frame(width: 1100, height: 785))
            view.frame = NSRect(x: 0, y: 0, width: 1100, height: 785)
            view.layoutSubtreeIfNeeded()
            let image = view.bitmapImageRepForCachingDisplay(in: view.bounds)!
            view.cacheDisplay(in: view.bounds, to: image)
            try image.representation(using: .png, properties: [:])!.write(to: URL(filePath: ".build/Workspace.png"))
        }
    }

    @MainActor
    static func waitForResults(_ store: Store) async {
        let deadline = Date().addingTimeInterval(15)
        while store.publishing {
            precondition(Date() < deadline, "Publication test timed out")
            await Task.yield()
        }
    }
}
