import Foundation

// TCP can split even the request line across reads. Parse only once the entire
// bounded HTTP header has arrived, including the terminating blank line.
struct OAuthCallback {
    enum Result: Equatable {
        case incomplete, invalid, denied, code(String)
    }

    static let limit = 16_384
    private static let terminator = Data("\r\n\r\n".utf8)
    private var data = Data()
    let state: String

    init(state: String) { self.state = state }

    mutating func append(_ chunk: Data) -> Result {
        guard chunk.count <= Self.limit - data.count else { return .invalid }
        let start = max(0, data.count - 3)
        data.append(chunk)
        guard data.range(of: Self.terminator, in: start..<data.count) != nil else {
            return data.count == Self.limit ? .invalid : .incomplete
        }
        guard let end = data.firstIndex(of: 13),
              let line = String(data: data[..<end], encoding: .ascii) else { return .invalid }
        let parts = line.split(separator: " ", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0] == "GET", parts[2].hasPrefix("HTTP/1."),
              parts[1].hasPrefix("/callback?"),
              let url = URLComponents(string: String(parts[1])), url.fragment == nil,
              let items = url.queryItems else { return .invalid }
        let states = items.filter { $0.name == "state" }
        guard states.count == 1, states[0].value == state else { return .invalid }
        let codes = items.filter { $0.name == "code" }
        if items.contains(where: { $0.name == "error" }) { return codes.isEmpty ? .denied : .invalid }
        guard codes.count == 1, let code = codes[0].value, !code.isEmpty else { return .invalid }
        return .code(code)
    }
}
