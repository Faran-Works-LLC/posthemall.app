import Foundation

extension Credential {
    static func manualX(token: String, clientID: String, refresh: String) throws -> Credential {
        let fields = [token, clientID, refresh].map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        guard !fields[0].isEmpty, fields.allSatisfy({ $0.utf8.allSatisfy { (33...126).contains($0) } }) else {
            throw Problem("Enter an X user access token. Credentials cannot contain spaces.")
        }
        guard fields[1].isEmpty == fields[2].isEmpty else {
            throw Problem("For X auto-refresh, enter both the client ID and refresh token or leave both blank.")
        }
        if fields[1].isEmpty { return Credential(token: fields[0]) }
        return Credential(token: fields[0], clientID: fields[1], refresh: fields[2])
    }

    var canRenew: Bool { clientID?.isEmpty == false && refresh?.isEmpty == false }
    var expiring: Bool { expires.map { $0.timeIntervalSinceNow < 90 } ?? false }
}

extension Client {
    private func renewX(_ old: Credential) async throws -> Credential {
        guard let refresh = old.refresh, let id = old.clientID, old.canRenew else {
            throw Problem("The X access token expired. Reconnect in Manage channels.")
        }
        var renewed: Credential
        do {
            renewed = try await exchange(.x, clientID: id, parameters: [
                "grant_type": "refresh_token", "refresh_token": refresh
            ])
        } catch is RequestRejected {
            throw Problem("X declined the refresh. Reconnect with a matching public client ID and refresh token.")
        }
        if renewed.refresh?.isEmpty != false { renewed.refresh = refresh }
        renewed.identity = old.identity
        return renewed
    }

    // Manual credentials initially have no expiry. A 401 from the read-only
    // identity lookup can trigger one renewal. Never replay a write here.
    func checkedX(_ auth: Credential, rotated: @Sendable (Credential) throws -> Void = { _ in }) async throws -> (Credential, Profile) {
        if !auth.expiring {
            do {
                return (auth, try await verify(.x, auth))
            } catch let error as RequestRejected where error.unauthorized && auth.canRenew {
                // Continue with the single refresh attempt below.
            }
        }
        let renewed = try await renewX(auth)
        let profile: Profile
        do {
            profile = try await verify(.x, renewed)
        } catch {
            // Keep a rotated token if a transient lookup failure interrupts the
            // check. The next preflight must verify it against the stored ID.
            if !(error is RequestRejected) { try rotated(renewed) }
            throw error
        }
        guard auth.identity == nil || auth.identity == profile.identity else {
            throw Problem("The refresh token belongs to a different X account. Reconnect this channel.")
        }
        try rotated(renewed)
        return (renewed, profile)
    }
}
