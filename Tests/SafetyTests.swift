import Foundation
import AppKit

func isVerification(_ request: URLRequest) -> Bool {
    let path = request.url!.path
    return request.httpMethod == "GET" && (path.hasSuffix("/me") || path == "/v2/userinfo" || path.hasPrefix("/rest/organizations/"))
}

extension BrandTests {
    @MainActor
    static func testPublishingSafety() async throws {
        let suite = "post-them-all.safety." + UUID().uuidString
        let prefs = UserDefaults(suiteName: suite)!
        defer { prefs.removePersistentDomain(forName: suite) }
        let api = MockAPI()
        let vault = MemoryVault()
        let client = Client(api)
        let store = Store(defaults: prefs, vault: vault, client: client)
        let brand = store.brand.id
        let x = Channel(brandID: brand, platform: .x)
        for p in Platform.allCases {
            try store.connect(p, brandID: brand, credential: Credential(token: "1-\(p.rawValue)"),
                              profile: Profile(id: "100", name: "Example", organization: p == .linkedin ? true : nil))
        }
        let valid = try vault.read(x)
        store.selected = [.x, .facebook]
        store.draft.text = "Preflight"
        func blocked() async {
            store.publish()
            await waitForResults(store)
            let requests = await api.drain()
            precondition(requests.allSatisfy { isVerification($0) || $0.url!.path == "/2/oauth2/token" })
            precondition(store.checkError != nil && store.failures.count == 2)
            store.finish()
            precondition(store.draft.text == "Preflight" && store.selected == [.x, .facebook])
        }
        try vault.remove(x)
        await blocked()
        var bad = valid
        bad.identity = "account:wrong"
        try vault.save(bad, for: x)
        await blocked()
        bad = valid
        bad.expires = .distantPast
        try vault.save(bad, for: x)
        await blocked()
        bad.refresh = "mock"
        bad.clientID = "client"
        try vault.save(bad, for: x)
        await api.simulate(.http(400), path: "/2/oauth2/token")
        await blocked()
        try vault.save(valid, for: x)
        await api.simulate(.wrongAccount, path: "/2/users/me")
        await blocked()
        await api.simulate(.http(401), path: "/2/users/me")
        await blocked()
        print("PASS Missing, mismatched, expired, unrefreshable or rejected credentials stop the entire batch")

        // One uncertain delivery and one definite rejection. Only Facebook may retry.
        await api.simulate(.missingID, path: "/2/tweets")
        store.publish()
        await waitForResults(store)
        precondition(store.uncertain == [.x] && store.failures == [.facebook] && !store.complete)
        _ = await api.drain()
        store.publish(retrying: true)
        await waitForResults(store)
        let retry = await api.drain()
        precondition(retry.count == 2 && retry.allSatisfy { $0.url?.host == "graph.facebook.com" })
        precondition(store.uncertain == [.x] && store.failures.isEmpty && !store.complete)
        store.finish()
        precondition(!store.draft.empty && store.selected.isEmpty)

        let restart = Store(defaults: prefs, vault: vault, client: client)
        restart.selected = [.x, .facebook]
        restart.draft = store.draft
        restart.publish()
        await waitForResults(restart)
        restart.publish(retrying: true)
        await waitForResults(restart)
        let suppressed = await api.drain()
        precondition(suppressed.isEmpty && restart.uncertain == [.x])
        precondition(restart.outcomes[.facebook] == .held)
        restart.resolve(.x, found: false)
        precondition(restart.failures == [.x])
        restart.publish(retrying: true)
        await waitForResults(restart)
        let verifiedRetry = await api.drain()
        precondition(verifiedRetry.filter { $0.url?.path == "/2/tweets" }.count == 1)
        precondition(verifiedRetry.allSatisfy { $0.url?.host == "api.x.com" })
        precondition(restart.outcomes[.x]?.wasSent == true && !restart.complete)
        restart.finish()
        precondition(restart.selected.isEmpty && !restart.draft.empty)
        restart.selected = Set(Platform.allCases)
        print("PASS Missing post ID stays out of retry across mixed results, draft return and relaunch")

        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 32, pixelsHigh: 32, bitsPerSample: 8,
                                      samplesPerPixel: 3, hasAlpha: false, isPlanar: false, colorSpaceName: .deviceRGB,
                                      bytesPerRow: 0, bitsPerPixel: 0)!
        let photo = try Photo(data: bitmap.representation(using: .jpeg, properties: [:])!,
                              remote: URL(string: "https://example.org/test.jpg"), name: "test.jpg")
        restart.draft = Draft(text: "Delivery check", photo: photo)
        await api.simulate(.timeout, path: "/2/tweets")
        await api.simulate(.http(503), path: "/v27.0/100/photos")
        await api.simulate(.http(408), path: "/v27.0/100/media_publish")
        await api.simulate(.missingID, path: "/rest/posts")
        restart.publish()
        await waitForResults(restart)
        precondition(restart.uncertain == Platform.allCases && restart.failures.isEmpty)
        _ = await api.drain()
        for p in Platform.allCases { restart.resolve(p, found: true) }
        restart.publish(retrying: true)
        let afterConfirmation = await api.drain()
        precondition(afterConfirmation.isEmpty && restart.complete)
        restart.finish()
        precondition(restart.draft.empty)

        restart.selected = [.x]
        restart.draft = Draft(text: "Media failure", photo: photo)
        await api.simulate(.timeout, path: "/2/media/upload")
        restart.publish()
        await waitForResults(restart)
        precondition(restart.failures == [.x] && restart.uncertain.isEmpty)
        let uploadFailure = await api.drain()
        precondition(!uploadFailure.contains { $0.url?.path == "/2/tweets" })
        print("PASS Uncertain writes on all platforms require review, failed media uploads remain retryable")
    }

    @MainActor
    static func testRecovery() throws {
        let suite = "post-them-all.recovery." + UUID().uuidString
        let prefs = UserDefaults(suiteName: suite)!
        defer { prefs.removePersistentDomain(forName: suite) }
        let vault = MemoryVault()
        let store = Store(defaults: prefs, vault: vault)
        try store.rename(["One", "Two", "Three", "Four"])
        for index in 0..<4 {
            store.switchBrand(to: index)
            try store.connect(.x, brandID: store.brand.id, credential: Credential(token: "\(index)-X"),
                              profile: Profile(id: "\(index)00", name: "Name \(index)"))
        }
        let expected = store.brands
        let primary = BrandStorage.primary
        var records = try JSONSerialization.jsonObject(with: prefs.data(forKey: primary)!) as! [[String: Any]]
        records[1]["id"] = "damaged"
        let corrupted = try JSONSerialization.data(withJSONObject: records)
        prefs.set(corrupted, forKey: primary)
        let recovered = Store(defaults: prefs, vault: vault)
        precondition(recovered.brands == expected && recovered.recoveryNotice != nil)
        precondition(prefs.data(forKey: primary) == corrupted)
        let secondLoad = Store(defaults: prefs, vault: vault)
        precondition(secondLoad.brands == expected)
        try recovered.rename(["First", "Second", "Third", "Fourth"])
        let saved = Store(defaults: prefs, vault: vault)
        precondition(saved.brands == recovered.brands && saved.recoveryNotice == nil)
        let archives = prefs.dictionaryRepresentation().filter { $0.key.hasPrefix(BrandStorage.archive) }
        precondition(archives.count == 1)
        precondition(archives.values.contains { ($0 as? Data) == corrupted })

        prefs.set(Data("broken".utf8), forKey: primary)
        let all = Store(defaults: prefs, vault: vault)
        precondition(all.brands == saved.brands)
        for index in 0..<4 { prefs.removeObject(forKey: BrandStorage.backup + String(index)) }
        prefs.set(corrupted, forKey: primary)
        let partial = Store(defaults: prefs, vault: vault)
        for index in [0, 2, 3] { precondition(partial.brands[index] == expected[index]) }
        precondition(partial.brands[1].profiles.isEmpty && partial.recoveryNotice != nil)
        let repeatLoad = Store(defaults: prefs, vault: vault)
        precondition(repeatLoad.recoveryNotice?.contains("Brand 2") == true)
        print("PASS Recovery preserves original settings, restores damaged slots and salvages healthy records without backups")
    }
}
