// Read back a disposable message only in the newly launched EvonWork process.
// Never send keystrokes to the frontmost app or touch the clipboard.
import AppKit
import ApplicationServices

let args = CommandLine.arguments
guard args.count == 3, let pid = Int32(args[1]), AXIsProcessTrusted() else { exit(2) }
let application = AXUIElementCreateApplication(pid)
let deadline = ProcessInfo.processInfo.systemUptime + 10
let marker = UUID().uuidString

func attribute(_ element: AXUIElement, _ key: String) -> CFTypeRef? {
    var value: CFTypeRef?
    AXUIElementCopyAttributeValue(element, key as CFString, &value)
    return value
}

func findField(_ element: AXUIElement, _ depth: Int) -> AXUIElement? {
    guard depth < 32 else { return nil }
    if attribute(element, "AXRole") as? String == "AXTextArea",
       ["AXTitle", "AXDescription"].contains(where: {
           attribute(element, $0) as? String == "New message"
       }) {
        return element
    }
    for child in attribute(element, "AXChildren") as? [AXUIElement] ?? [] {
        if let field = findField(child, depth + 1) { return field }
    }
    return nil
}

while ProcessInfo.processInfo.systemUptime < deadline {
    RunLoop.current.run(until: Date().addingTimeInterval(0.01))
    guard let app = NSRunningApplication(processIdentifier: pid),
          app.bundleIdentifier == "app.evoninfer.studio",
          app.executableURL?.standardizedFileURL.path == args[2] else { continue }
    for window in attribute(application, "AXWindows") as? [AXUIElement] ?? [] {
        guard let field = findField(window, 0),
              attribute(field, "AXEnabled") as? Bool == true,
              attribute(field, "AXValue") as? String == "" else { continue }
        guard AXUIElementSetAttributeValue(field, "AXFocused" as CFString, kCFBooleanTrue) == .success,
              AXUIElementSetAttributeValue(field, "AXValue" as CFString, marker as CFString) == .success,
              attribute(field, "AXValue") as? String == marker else { exit(3) }
        print("editable")
        fflush(stdout)
        exit(0)
    }
}
exit(4)
