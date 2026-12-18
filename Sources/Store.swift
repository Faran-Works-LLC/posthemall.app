import SwiftUI

enum Panel: Identifiable {
    case brands, accounts(Platform?), image, results
    var id: Int {
        switch self { case .brands: 0; case .accounts: 1; case .image: 2; case .results: 3 }
    }
}

@MainActor
final class Store: ObservableObject {
    private let defaults: UserDefaults
    private let vault: any CredentialStore
    private let client: Client
    @Published private(set) var brands: [Brand]
    @Published private(set) var activeIndex: Int
    @Published private var composition = Composition()
    private var drafts: [UUID: Composition] = [:]
    @Published var panel: Panel?
    @Published var warning: String?
    @Published private(set) var outcomes: [Platform: Outcome] = [:]
    @Published private(set) var publishing = false
    @Published private(set) var checkError: String?
    @Published var recoveryNotice: String?
    private var batch: PublishBatch?
    private var storage: BrandStorage { BrandStorage(defaults: defaults) }

    var brand: Brand { brands[activeIndex] }
    var profiles: [Platform: Profile] { brand.profiles }
    var draft: Draft {
        get { composition.draft }
        set { composition.draft = newValue }
    }
    var selected: Set<Platform> {
        get { composition.selected }
        set { composition.selected = newValue }
    }
    var preview: Platform {
        get { composition.preview }
        set { composition.preview = newValue }
    }

    init(defaults: UserDefaults = .standard, vault: any CredentialStore = Vault(), client: Client = Client()) {
        self.defaults = defaults
        self.vault = vault
        self.client = client
        let saved = BrandStorage(defaults: defaults).load()
        brands = saved.brands
        activeIndex = saved.brands.firstIndex { $0.id.uuidString == defaults.string(forKey: "activeBrand") } ?? 0
        recoveryNotice = saved.notice
    }

    func switchBrand(to index: Int) {
        guard !publishing, panel == nil, batch == nil, brands.indices.contains(index), index != activeIndex else { return }
        drafts[brand.id] = composition
        activeIndex = index
        composition = drafts.removeValue(forKey: brand.id) ?? Composition()
        defaults.set(brand.id.uuidString, forKey: "activeBrand")
    }

    func rename(_ names: [String]) throws {
        let clean = names.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        guard !publishing, clean.count == brands.count,
              clean.allSatisfy({ !$0.isEmpty && $0.count <= 40 && !$0.contains(where: \.isNewline) }) else {
            throw Problem("Give each brand a name of 1–40 characters.")
        }
        guard Set(clean.map { $0.lowercased() }).count == clean.count else {
            throw Problem("Use a different name for each brand.")
        }
        var updated = brands
        for i in updated.indices { updated[i].name = clean[i] }
        storage.save(updated, data: try JSONEncoder().encode(updated))
        brands = updated
    }

    func connect(_ platform: Platform, brandID: UUID, credential: Credential?, profile: Profile?) throws {
        guard brand.id == brandID, !publishing, batch == nil else {
            throw Problem("Return to the intended brand and try again.")
        }
        let channel = Channel(brandID: brandID, platform: platform)
        var updated = brands
        updated[activeIndex].profiles[platform] = profile
        let data = try JSONEncoder().encode(updated)
        switch (credential, profile) {
        case (var auth?, let account?):
            if let other = brands.first(where: { $0.id != brandID && $0.profiles[platform]?.identity == account.identity }) {
                throw Problem("This \(platform.rawValue) account belongs to \(other.name). Sign in with a different account.")
            }
            auth.identity = account.identity
            try vault.save(auth, for: channel)
            preview = platform
        case (nil, nil):
            try vault.remove(channel)
        default:
            throw Problem("Missing credentials or account details.")
        }
        storage.save(updated, data: data)
        brands = updated
    }

    var destinations: [Platform] { Platform.allCases.filter { selected.contains($0) } }
    var missing: [Platform] { destinations.filter { profiles[$0] == nil } }
    var issue: String? { destinations.lazy.compactMap { self.draft.issue(for: $0) }.first }
    var shortest: Platform? { destinations.min { $0.limit < $1.limit } }
    var ready: Bool { !publishing && !selected.isEmpty && !draft.empty && issue == nil && missing.isEmpty }
    var failures: [Platform] { Platform.allCases.filter { outcomes[$0]?.isFailed == true } }

    func toggle(_ p: Platform) {
        if selected.contains(p) {
            selected.remove(p)
            if preview == p { preview = destinations.first ?? p }
        } else {
            selected.insert(p)
            preview = p
        }
    }

    var checking: Bool { outcomes.values.contains(.checking) }
    var uncertain: [Platform] { Platform.allCases.filter { outcomes[$0]?.isUnknown == true } }
    var complete: Bool { !outcomes.isEmpty && outcomes.values.allSatisfy(\.wasSent) }

    func publish(retrying: Bool = false) {
        guard !publishing else { return }
        let targets = retrying ? failures : destinations
        guard !targets.isEmpty else { return }
        if !retrying {
            guard ready, panel == nil, batch == nil else { return }
            outcomes = [:]
            batch = PublishBatch(brand: brand, draft: draft)
        }
        guard let batch, batch.brand == brand else { return }
        checkError = nil
        panel = .results
        let pending = targets.filter { defaults.bool(forKey: batch.pendingKey($0)) }
        if !pending.isEmpty {
            for platform in targets {
                outcomes[platform] = pending.contains(platform) ? .unknown : .held
            }
            return
        }

        publishing = true
        for platform in targets { outcomes[platform] = .checking }
        Task {
            defer { publishing = false }
            do {
                let jobs = try await batch.prepare(targets, client: client, vault: vault)
                for platform in targets {
                    defaults.set(true, forKey: batch.pendingKey(platform))
                    outcomes[platform] = .sending
                }
                await batch.deliver(jobs, client: client) { [weak self] platform, result in
                    if !result.isUnknown { self?.defaults.removeObject(forKey: batch.pendingKey(platform)) }
                    self?.outcomes[platform] = result
                }
            } catch {
                checkError = error.localizedDescription
                for platform in targets { outcomes[platform] = .failed("Not sent · Account check failed") }
            }
        }
    }

    // Only an explicit account check by the user can release an uncertain delivery.
    func resolve(_ platform: Platform, found: Bool) {
        guard !publishing, let batch, outcomes[platform] == .unknown else { return }
        defaults.removeObject(forKey: batch.pendingKey(platform))
        outcomes[platform] = found ? .confirmed : .failed("You confirmed this post is missing. Ready to retry.")
    }

    func finish() {
        guard !publishing, batch?.brand.id == brand.id else { return }
        if complete {
            composition = Composition()
        } else {
            selected = Set(failures)
            preview = failures.first ?? uncertain.first ?? .x
        }
        batch = nil
        checkError = nil
        outcomes.removeAll()
        panel = nil
    }
}
