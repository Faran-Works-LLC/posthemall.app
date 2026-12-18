import Foundation
import JavaScriptCore

// Execute the bundled twitter-text parser locally. Only the static resource is
// evaluated as JavaScript. Draft text always crosses the bridge as a string.
enum XText {
    private static let lock = NSLock()
    private static let parser: JSValue? = {
        #if TESTING
        let file = URL(filePath: "Resources/TextParser.js")
        #else
        guard let file = Bundle.main.url(forResource: "TextParser", withExtension: "js") else { return nil }
        #endif
        guard let source = try? String(contentsOf: file, encoding: .utf8), let context = JSContext() else { return nil }
        context.evaluateScript(source)
        guard context.exception == nil, let function = context.objectForKeyedSubscript("postLength"),
              function.isObject else { return nil }
        return function
    }()

    static var available: Bool { parser != nil }

    static func length(_ text: String) -> Int {
        lock.withLock {
            guard let result = parser?.call(withArguments: [text]), result.isNumber else {
                return Platform.x.limit + 1
            }
            return Int(result.toInt32())
        }
    }
}
