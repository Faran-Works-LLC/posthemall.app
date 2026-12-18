import Foundation
import AppKit

private actor InstagramSimulation: Transport {
    let statuses: [String]
    var requests = 0
    var published = 0
    var scheduled: [ContinuousClock.Instant] = []

    init(_ statuses: [String]) { self.statuses = statuses }
    func wait(until deadline: ContinuousClock.Instant) { scheduled.append(deadline) }

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let url = request.url!
        let result: JSON
        switch url.lastPathComponent {
        case "media": result = ["id": "container"]
        case "container":
            precondition(requests < statuses.count)
            result = ["status_code": statuses[requests]]
            requests += 1
        case "media_publish":
            published += 1
            result = ["id": "posted"]
        default: fatalError("Unexpected Instagram request")
        }
        return try (JSONSerialization.data(withJSONObject: result), HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!)
    }

    func check(expectedCount: Int, writes: Int) {
        precondition(requests == expectedCount && published == writes)
        precondition(scheduled.count == requests - 1)
        for (left, right) in zip(scheduled, scheduled.dropFirst()) {
            precondition(left.duration(to: right) == .seconds(60))
        }
    }
}

extension BrandTests {
    static func testInstagram(photo: Photo) async throws {
        let processing = Array(repeating: "IN_PROGRESS", count: 5)
        for status in ["FINISHED", "IN_PROGRESS", "EXPIRED", "ERROR", "PUBLISHED"] {
            let statuses = (status == "FINISHED" || status == "IN_PROGRESS") ? processing + [status] : [status]
            let api = InstagramSimulation(statuses)
            let client = Client(api, waitUntil: { await api.wait(until: $0) })
            do {
                let id = try await client.publish(Draft(text: "Example", photo: photo), to: .instagram,
                                                  profile: Profile(id: "123", name: "Example"), token: "mock")
                precondition(id == "posted" && status == "FINISHED")
            } catch is UnconfirmedDelivery {
                precondition(status == "PUBLISHED")
            } catch let error as Problem {
                precondition(["ERROR", "IN_PROGRESS", "EXPIRED"].contains(status))
                if status == "IN_PROGRESS" { precondition(error.localizedDescription.contains("five minutes")) }
            }
            await api.check(expectedCount: statuses.count, writes: status == "FINISHED" ? 1 : 0)
        }
        print("PASS Instagram readiness at minute five, timeout, expiry, processing error and already published")
    }

    static func testCallback() {
        let request = Data("GET /callback?state=check&code=abc%2Bdef%3D HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".utf8)
        for split in 1..<request.count {
            var parser = OAuthCallback(state: "check")
            precondition(parser.append(request.prefix(split)) == .incomplete)
            precondition(parser.append(request.suffix(from: split)) == .code("abc+def="))
        }
        var bytes = OAuthCallback(state: "check")
        for (index, byte) in request.enumerated() {
            let result = bytes.append(Data([byte]))
            precondition(result == (index + 1 == request.count ? .code("abc+def=") : .incomplete))
        }
        for query in ["code=test", "state=bad&code=test", "state=check&state=bad&code=x", "state=check&code=a&code=b", "state=check&code="] {
            var bad = OAuthCallback(state: "check")
            precondition(bad.append(Data("GET /callback?\(query) HTTP/1.1\r\n\r\n".utf8)) == .invalid)
        }
        var denied = OAuthCallback(state: "check")
        precondition(denied.append(Data("GET /callback?state=check&error=access_denied HTTP/1.1\r\n\r\n".utf8)) == .denied)
        var oversized = OAuthCallback(state: "check")
        precondition(oversized.append(Data(repeating: 65, count: OAuthCallback.limit)) == .invalid)
        print("PASS Split and byte-at-a-time callbacks, percent decoding, state checks, denial and header limits")
    }

    static func testXLength() {
        precondition(XText.available)
        for (text, expected) in [
            ("", 0), ("© ®", 3), ("©️", 2), ("e\u{301}", 1), ("東京", 4),
            ("🥹", 2), ("👨‍👩‍👧‍👦", 2), ("👩🏿‍💻", 2), ("🧑‍🚀", 2), ("🙂‍↕️", 2), ("🇨🇦", 2), ("1️⃣", 2),
            ("http://twitter.com/.", 24), ("example.com", 23), ("https://example.com/path...", 26),
            ("(https://example.com)", 25), ("example.com https://example.org", 47),
            ("https://example.org/wiki/ABC_(123)", 23), ("hello@example.com", 17)
        ] {
            let actual = Platform.x.count(text)
            precondition(actual == expected, "\(text) expected \(expected), got \(actual)")
        }
        let limit = String(repeating: "a", count: 256) + " https://example.com"
        precondition(Platform.x.count(limit) == 280 && Draft(text: limit).issue(for: .x) == nil)
        precondition(Platform.x.count(limit + ".") == 281 && Draft(text: limit + ".").issue(for: .x) != nil)
        print("PASS X text weights for punctuation, bare URLs, balanced parentheses, NFC, CJK, emoji and 280/281 boundaries")
    }

    @MainActor
    static func testXRenewal() async throws {
        let suite = "post-them-all.xrefresh." + UUID().uuidString
        let prefs = UserDefaults(suiteName: suite)!
        defer { prefs.removePersistentDomain(forName: suite) }
        let api = MockAPI()
        let client = Client(api)
        let vault = MemoryVault()
        let store = Store(defaults: prefs, vault: vault, client: client)
        let manual = try Credential.manualX(token: "  2-access\n", clientID: " public-ID ", refresh: " refresh+/=\n")
        precondition(manual.canRenew && manual.expires == nil && manual.token == "2-access")
        for (id, refresh) in [("client", ""), ("", "refresh"), ("client", "two words")] {
            do {
                _ = try Credential.manualX(token: "token", clientID: id, refresh: refresh)
                fatalError("Bad manual fields were accepted")
            } catch is Problem {}
        }
        let accessOnly = try Credential.manualX(token: "2-access", clientID: "", refresh: "")
        precondition(!accessOnly.canRenew)
        await api.simulate(.http(401), path: "/2/users/me")
        do {
            _ = try await client.checkedX(accessOnly)
            fatalError("Expired token without renewal should be rejected")
        } catch is RequestRejected {}
        let single = await api.drain()
        precondition(single.count == 1)
        await api.simulate(.http(401), path: "/2/users/me")
        let (newAuth, verified) = try await client.checkedX(manual)
        precondition(newAuth.refresh == "next" && verified.id == "200")
        _ = await api.drain()
        let x = Channel(brandID: store.brand.id, platform: .x)
        try store.connect(.x, brandID: store.brand.id, credential: manual, profile: verified)
        store.selected = [.x]
        store.draft.text = "Test refresh"
        await api.simulate(.http(401), path: "/2/users/me")
        store.publish()
        await waitForResults(store)
        let requests = await api.drain()
        precondition(store.complete)
        precondition(requests.map { $0.url!.path } == ["/2/users/me", "/2/oauth2/token", "/2/users/me", "/2/tweets"])
        let form = String(decoding: requests[1].httpBody!, as: UTF8.self)
        precondition(form == "client_id=public-ID&grant_type=refresh_token&refresh_token=refresh%2B%2F%3D")
        let saved = try vault.read(x)
        precondition(saved.refresh == "next" && saved.expires != nil && saved.identity == verified.identity)
        precondition(requests.last?.value(forHTTPHeaderField: "Authorization") == "Bearer 2-X-new")
        store.finish()

        // A mismatched refresh token must never switch a configured brand.
        store.switchBrand(to: 1)
        let other = Channel(brandID: store.brand.id, platform: .x)
        try store.connect(.x, brandID: store.brand.id, credential: try .manualX(token: "1-access", clientID: "wrong", refresh: "wrong"),
                          profile: Profile(id: "100", name: "Other"))
        store.selected = [.x]
        store.draft.text = "Other"
        await api.simulate(.http(401), path: "/2/users/me")
        store.publish()
        await waitForResults(store)
        let mismatch = await api.drain()
        precondition(store.checkError != nil && !mismatch.contains { $0.url!.path == "/2/tweets" })
        let original = try vault.read(other)
        precondition(original.token == "1-access")
        store.finish()
        await api.simulate(.http(403), path: "/2/users/me")
        store.publish()
        await waitForResults(store)
        let forbidden = await api.drain()
        precondition(forbidden.count == 1 && store.checkError != nil)
        print("PASS Manual X token setup, expiry, one-time renewal, rotation, access-only use and cross-account protection")
    }
}
