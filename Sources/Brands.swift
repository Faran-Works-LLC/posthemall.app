import Foundation
import CryptoKit

struct Brand: Identifiable, Codable, Equatable {
    let id: UUID
    var name: String
    var profiles: [Platform: Profile] = [:]

    // Only the original brand owns the pre-brand Keychain item names.
    static let originalID = UUID(uuidString: "9D3499C1-83AB-48F8-8652-CDBA303F33F1")!

    static let count = 4
}

// The primary key remains compatible with the original four-brand release.
// Keep a second copy of each record independently so one damaged record cannot
// invalidate the other backups.
struct BrandStorage {
    let defaults: UserDefaults
    static let primary = "brands.v1"
    static let backup = "brands.backup.v1."
    static let archive = "brands.damaged.v1."

    struct Loaded {
        let brands: [Brand]
        let notice: String?
    }

    private func decode(_ data: Data?) -> Brand? {
        guard let data, let brand = try? JSONDecoder().decode(Brand.self, from: data),
              !brand.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              brand.profiles.values.allSatisfy({ !$0.id.isEmpty && !$0.name.isEmpty }) else { return nil }
        return brand
    }

    private func saveBackup(_ brands: [Brand], skipping: Set<Int> = []) {
        for (index, brand) in brands.enumerated() where !skipping.contains(index) {
            if let data = try? JSONEncoder().encode(brand) {
                defaults.set(data, forKey: Self.backup + String(index))
            }
        }
    }

    func save(_ brands: [Brand], data: Data) {
        defaults.set(data, forKey: Self.primary)
        saveBackup(brands)
    }

    func load() -> Loaded {
        let raw = defaults.object(forKey: Self.primary)
        let records = (raw as? Data).flatMap { try? JSONSerialization.jsonObject(with: $0) as? [Any] } ?? []
        let backups = (0..<Brand.count).map { decode(defaults.data(forKey: Self.backup + String($0))) }
        let initial = raw == nil && backups.allSatisfy { $0 == nil }
        let legacy = initial ? defaults.data(forKey: "profiles").flatMap {
            try? JSONDecoder().decode([Platform: Profile].self, from: $0)
        } : nil
        var damaged = !initial && records.count != Brand.count
        var reset = Set<Int>()
        var brands: [Brand] = []
        for index in 0..<Brand.count {
            let data = records.indices.contains(index) ? try? JSONSerialization.data(withJSONObject: records[index], options: .fragmentsAllowed) : nil
            let backup = backups[index]
            func usable(_ brand: Brand) -> Bool {
                guard (index == 0) == (brand.id == Brand.originalID),
                      !brands.contains(where: { $0.id == brand.id }) else { return false }
                // Slot IDs never change when a brand is renamed or reconnected.
                return backup == nil || backup?.id == brand.id
            }
            if let brand = decode(data), usable(brand) {
                brands.append(brand)
                continue
            }
            if !initial { damaged = true }
            if let backup, usable(backup) {
                brands.append(backup)
            } else {
                let name = "Brand \(index + 1)"
                if !initial { reset.insert(index) }
                brands.append(Brand(id: index == 0 ? Brand.originalID : UUID(), name: name,
                                    profiles: index == 0 ? legacy ?? [:] : [:]))
            }
        }
        if damaged {
            if let raw {
                let data = (raw as? Data) ?? (try? PropertyListSerialization.data(fromPropertyList: raw, format: .binary, options: 0))
                let suffix = data.map { Data(SHA256.hash(data: $0)).base64EncodedString() } ?? UUID().uuidString
                defaults.set(raw, forKey: Self.archive + suffix)
            }
            // Leave the original in place until an edit. Never back up an empty
            // placeholder as if it were a successfully recovered brand.
            saveBackup(brands, skipping: reset)
            let names = reset.sorted().map { brands[$0].name }.joined(separator: ", ")
            let detail = reset.isEmpty ? "Recovered the affected brands from backup." :
                "No usable backup for \(names). Rename and reconnect those slots."
            return Loaded(brands: brands, notice: "\(detail) Review your channels before publishing.")
        }
        if initial, let data = try? JSONEncoder().encode(brands) {
            save(brands, data: data)
        } else {
            saveBackup(brands)
        }
        return Loaded(brands: brands, notice: nil)
    }
}

struct Channel: Hashable, Sendable {
    let brandID: UUID
    let platform: Platform

    var key: String {
        brandID == Brand.originalID ? platform.rawValue : "\(brandID.uuidString)/\(platform.rawValue)"
    }
}

struct Composition {
    var draft = Draft()
    var selected = Set(Platform.allCases)
    var preview = Platform.x
}
