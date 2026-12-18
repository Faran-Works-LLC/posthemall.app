import Foundation

typealias JSON = [String: Any]

struct RequestRejected: LocalizedError {
    let errorDescription: String?
    let unauthorized: Bool
    init(_ message: String, unauthorized: Bool = false) {
        self.errorDescription = message
        self.unauthorized = unauthorized
    }
}

// A final write may have committed even when its response was lost.
struct UnconfirmedDelivery: Error {}

func formEncoded(_ fields: [String: String]) -> String {
    let safe = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_~."))
    func escape(_ value: String) -> String { value.addingPercentEncoding(withAllowedCharacters: safe)! }
    return fields.sorted { $0.key < $1.key }.map { "\(escape($0.key))=\(escape($0.value))" }.joined(separator: "&")
}

protocol Transport: Sendable {
    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse)
}

private final class NoRedirect: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

struct HTTP: Transport {
    static let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpShouldSetCookies = false
        config.urlCache = nil
        config.timeoutIntervalForResource = 90
        return URLSession(configuration: config, delegate: NoRedirect(), delegateQueue: nil)
    }()

    func send(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        do {
            let (data, response) = try await Self.session.data(for: request)
            guard let http = response as? HTTPURLResponse else { throw Problem("Invalid server response.") }
            return (data, http)
        } catch let e as URLError {
            throw Problem("Network error (\(e.errorCode)). Check your connection and the platform before retrying.")
        }
    }

    static func fetchImage(_ input: String) async throws -> Photo {
        guard let url = URL(string: input.trimmingCharacters(in: .whitespacesAndNewlines)),
              url.scheme?.lowercased() == "https", url.host != nil, url.user == nil, url.password == nil else {
            throw Problem("Enter a direct https:// link to a public image.")
        }
        let (bytes, response) = try await session.bytes(from: url)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw Problem("Use a direct, public image link without redirects.") }
        guard response.expectedContentLength <= Photo.maxBytes else { throw Problem("Choose an image under 5 MB.") }
        var data = Data()
        for try await byte in bytes {
            guard data.count < Photo.maxBytes else { throw Problem("Choose an image under 5 MB.") }
            data.append(byte)
        }
        return try Photo(data: data, remote: url, name: url.lastPathComponent.isEmpty ? "Web image" : url.lastPathComponent)
    }
}

struct Client: Sendable {
    let transport: any Transport
    let waitUntil: @Sendable (ContinuousClock.Instant) async throws -> Void

    init(_ transport: any Transport = HTTP(),
         waitUntil: @escaping @Sendable (ContinuousClock.Instant) async throws -> Void = { try await ContinuousClock().sleep(until: $0) }) {
        self.transport = transport
        self.waitUntil = waitUntil
    }

    static let facebook = "https://graph.facebook.com/v27.0"
    static let instagram = "https://graph.instagram.com/v27.0"

    func request(_ endpoint: String, token: String? = nil, json: JSON? = nil, form: [String: String]? = nil,
                 photo: Photo? = nil, upload: Bool = false, linkedin: Bool = false) async throws -> JSON {
        guard let url = URL(string: endpoint), url.scheme == "https" else { throw Problem("Invalid service URL.") }
        var req = URLRequest(url: url)
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if linkedin { req.setValue("2.0.0", forHTTPHeaderField: "X-Restli-Protocol-Version") }
        if linkedin && url.path.hasPrefix("/rest/") {
            req.setValue("202605", forHTTPHeaderField: "LinkedIn-Version")
        }
        if let photo {
            let mime = photo.jpeg ? "image/jpeg" : "image/png"
            if upload {
                req.httpBody = photo.data
                req.setValue(mime, forHTTPHeaderField: "Content-Type")
            } else {
                let boundary = UUID().uuidString
                var data = Data()
                for (key, value) in form ?? [:] {
                    data.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(key)\"\r\n\r\n\(value)\r\n".utf8))
                }
                let filename = photo.jpeg ? "post.jpg" : "post.png"
                data.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"source\"; filename=\"\(filename)\"\r\nContent-Type: \(mime)\r\n\r\n".utf8))
                data.append(photo.data)
                data.append(Data("\r\n--\(boundary)--\r\n".utf8))
                req.httpBody = data
                req.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
            }
        } else if let json {
            req.httpBody = try JSONSerialization.data(withJSONObject: json)
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        } else if let form {
            req.httpBody = Data(formEncoded(form).utf8)
            req.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        }
        req.httpMethod = upload ? "PUT" : req.httpBody == nil ? "GET" : "POST"
        let (data, response) = try await transport.send(req)
        var result = (try? JSONSerialization.jsonObject(with: data) as? JSON) ?? [:]
        let status = response.statusCode
        if !(200..<300).contains(status) || result["error"] != nil {
            let error = result["error"] as? JSON
            let code = error?["code"] as? Int
            if !(400...499).contains(status) || [408, 409, 499].contains(status) {
                throw Problem("Unexpected service response (HTTP \(status)).")
            }
            if status == 401 || code == 190 { throw RequestRejected("Token expired or invalid. Reconnect in Manage channels.", unauthorized: status == 401) }
            if status == 429 { throw RequestRejected("Rate limit reached. Wait before trying again.") }
            let details = [error?["message"], result["detail"], result["message"], result["error_description"], result["title"]]
            let detail = details.compactMap { $0 as? String }.first ?? "Check your account permissions and API access."
            let message = token.map { detail.replacingOccurrences(of: $0, with: "•••") } ?? detail
            throw RequestRejected("HTTP \(status) · \(message.prefix(260))")
        }
        if let id = response.value(forHTTPHeaderField: "x-restli-id") { result["id"] = id }
        return result
    }
}

func required(_ json: JSON, _ key: String = "id") throws -> String {
    if let value = json[key] as? String, !value.isEmpty { return value }
    if let value = json[key] as? NSNumber { return value.stringValue }
    throw Problem("The service did not return \(key). Check the account before retrying.")
}
