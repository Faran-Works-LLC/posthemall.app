import CryptoKit
import Foundation

// Keep retries tied to the original draft and the originally selected accounts.
struct PublishBatch: Sendable {
    let brand: Brand
    let draft: Draft
    private let photoHash: String

    init(brand: Brand, draft: Draft) {
        self.brand = brand
        self.draft = draft
        photoHash = draft.photo.map { Data(SHA256.hash(data: $0.data)).base64EncodedString() } ?? ""
    }

    // No text, image, link, account name or token is stored in the pending marker.
    func pendingKey(_ platform: Platform) -> String {
        let media = platform == .instagram ? draft.photo?.remote?.absoluteString ?? "" : photoHash
        let identity = brand.profiles[platform]?.identity ?? ""
        let input = [platform.rawValue, identity, media, draft.text].joined(separator: "\u{0}")
        return "pending.v1." + Data(SHA256.hash(data: Data(input.utf8))).base64EncodedString()
    }

    // Finish the entire local pass before doing even a token refresh or profile lookup.
    func prepare(_ platforms: [Platform], client: Client, vault: any CredentialStore) async throws -> [Delivery] {
        var jobs: [Delivery] = []
        for platform in platforms {
            do {
                guard let profile = brand.profiles[platform] else { throw Problem("Account missing.") }
                let channel = Channel(brandID: brand.id, platform: platform)
                let auth = try vault.read(channel)
                let legacy = brand.id == Brand.originalID && auth.identity == nil
                guard legacy || auth.identity == profile.identity else { throw Problem("Account mismatch.") }
                guard !auth.token.isEmpty, auth.token.utf8.allSatisfy({ (33...126).contains($0) }) else {
                    throw Problem("Invalid access token.")
                }
                if auth.expiring {
                    guard platform == .x, auth.canRenew else {
                        throw Problem("Access token expired.")
                    }
                }
                jobs.append(Delivery(channel: channel, profile: profile, credential: auth))
            } catch {
                throw Problem("\(platform.rawValue) · \(error.localizedDescription) Check Manage channels.")
            }
        }

        // Let each check finish even if a sibling fails. Cancelling a token
        // exchange halfway through can lose a single-use refresh token.
        let results = await withTaskGroup(of: Result<Delivery, Problem>.self) { group in
            for job in jobs {
                group.addTask {
                    do {
                        var auth = job.credential
                        let verified: Profile
                        if job.network == .x {
                            (auth, verified) = try await client.checkedX(auth) { rotated in
                                try vault.save(rotated, for: job.channel)
                            }
                        } else {
                            let organization = job.profile.organization == true ? job.profile.id : nil
                            verified = try await client.verify(job.network, auth, organization: organization)
                        }
                        guard verified.identity == job.profile.identity else {
                            throw Problem("The signed-in account changed. Reconnect in Manage channels.")
                        }
                        if auth.identity == nil {
                            auth.identity = verified.identity
                            try vault.save(auth, for: job.channel)
                        }
                        return .success(Delivery(channel: job.channel, profile: job.profile, credential: auth))
                    } catch {
                        return .failure(Problem("\(job.network.rawValue) · \(error.localizedDescription)"))
                    }
                }
            }
            var results: [Result<Delivery, Problem>] = []
            for await result in group { results.append(result) }
            return results
        }
        return try results.map { try $0.get() }
    }

    func deliver(_ jobs: [Delivery], client: Client, update: @MainActor @Sendable (Platform, Outcome) -> Void) async {
        await withTaskGroup(of: (Platform, Outcome).self) { group in
            for job in jobs {
                group.addTask {
                    do {
                        let id = try await client.publish(draft, to: job.network, profile: job.profile, token: job.credential.token)
                        return (job.network, .sent(id))
                    } catch is UnconfirmedDelivery {
                        return (job.network, .unknown)
                    } catch {
                        return (job.network, .failed(error.localizedDescription))
                    }
                }
            }
            for await (platform, result) in group { await update(platform, result) }
        }
    }
}
