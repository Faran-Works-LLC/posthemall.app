import AppKit
import Network
import CryptoKit

extension Data {
    var base64URL: String {
        base64EncodedString().replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }
}

extension Client {
    func exchange(_ platform: Platform, clientID: String, parameters: [String: String]) async throws -> Credential {
        let endpoint = platform == .x ? "https://api.x.com/2/oauth2/token" : "https://www.linkedin.com/oauth/v2/accessToken"
        var form = parameters
        form["client_id"] = clientID
        let data = try await request(endpoint, form: form)
        let expires = (data["expires_in"] as? NSNumber).map { Date().addingTimeInterval($0.doubleValue) }
        return try Credential(token: required(data, "access_token"), clientID: clientID,
                              refresh: data["refresh_token"] as? String, expires: expires)
    }
}

// Only active during interactive sign-in. All listener callbacks run on the main queue.
@MainActor
final class SignIn {
    static let redirect = "http://127.0.0.1:48761/callback"
    private var listener: NWListener?
    private var connections: [ObjectIdentifier: NWConnection] = [:]
    private var pending: CheckedContinuation<String, Error>?
    private var timeout: Task<Void, Never>?
    private var redirectURI = ""

    func authorize(_ platform: Platform, clientID: String) async throws -> Credential {
        let verifier = Data((0..<48).map { _ in UInt8.random(in: 0...255) }).base64URL
        let challenge = Data(SHA256.hash(data: Data(verifier.utf8))).base64URL
        let state = UUID().uuidString
        let x = platform == .x
        let params = NWParameters.tcp
        params.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: x ? 48761 : .any)
        let server = try NWListener(using: params)
        listener = server
        server.stateUpdateHandler = { [weak self, weak server] status in
            Task { @MainActor in
                guard let self, let server, self.listener === server else { return }
                switch status {
                case .ready:
                    guard let port = server.port else { self.cancel(); return }
                    self.redirectURI = "http://127.0.0.1:\(port)/callback"
                    let endpoint = x ? "https://x.com/i/oauth2/authorize" : "https://www.linkedin.com/oauth/native-pkce/authorization"
                    let scope = x ? "tweet.read tweet.write users.read media offline.access" : "openid profile w_member_social"
                    let query = formEncoded(["response_type": "code", "client_id": clientID, "scope": scope,
                                             "redirect_uri": self.redirectURI, "state": state,
                                             "code_challenge": challenge, "code_challenge_method": "S256"])
                    guard let url = URL(string: endpoint + "?" + query), NSWorkspace.shared.open(url) else {
                        self.finish(.failure(Problem("Could not open your browser."))); return
                    }
                case .failed(let error): self.finish(.failure(error))
                default: break
                }
            }
        }
        server.newConnectionHandler = { [weak self, weak server] connection in
            Task { @MainActor in
                guard let self, let server, self.listener === server, self.connections.count < 8 else {
                    connection.cancel()
                    return
                }
                self.connections[ObjectIdentifier(connection)] = connection
                connection.start(queue: .main)
                self.receive(connection, parser: OAuthCallback(state: state))
            }
        }
        let code: String = try await withCheckedThrowingContinuation { continuation in
            pending = continuation
            timeout = Task { [weak self] in
                do { try await Task.sleep(for: .seconds(180)) } catch { return }
                self?.finish(.failure(Problem("Sign-in timed out. Try again.")))
            }
            server.start(queue: .main)
        }
        return try await Client().exchange(platform, clientID: clientID, parameters: [
            "grant_type": "authorization_code", "code": code, "code_verifier": verifier, "redirect_uri": redirectURI
        ])
    }

    private func receive(_ connection: NWConnection, parser: OAuthCallback) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: OAuthCallback.limit) {
            [weak self] data, _, complete, error in
            Task { @MainActor in
                let key = ObjectIdentifier(connection)
                guard let self, self.connections[key] === connection else { connection.cancel(); return }
                var next = parser
                let result = data.map { next.append($0) } ?? .invalid
                if result == .incomplete, !complete, error == nil {
                    self.receive(connection, parser: next)
                    return
                }
                self.connections.removeValue(forKey: key)
                let response: Swift.Result<String, Error>
                switch result {
                case .invalid, .incomplete: connection.cancel(); return
                case .denied: response = .failure(Problem("Sign-in was declined. Check the app’s permissions."))
                case .code(let code): response = .success(code)
                }
                let message = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nReturn to Post Them all to finish connecting. You may close this tab."
                connection.send(content: Data(message.utf8), completion: .contentProcessed { _ in connection.cancel() })
                self.finish(response)
            }
        }
    }

    func cancel() { finish(.failure(CancellationError())) }

    private func finish(_ result: Result<String, Error>) {
        listener?.cancel()
        listener = nil
        connections.values.forEach { $0.cancel() }
        connections.removeAll()
        timeout?.cancel()
        pending?.resume(with: result)
        pending = nil
    }
}
