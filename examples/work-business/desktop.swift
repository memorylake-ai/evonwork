import AppKit
import ApplicationServices

let args = CommandLine.arguments
guard args.count == 3, let pid = Int32(args[1]) else { exit(2) }
let deadline = Date().addingTimeInterval(8)
while NSRunningApplication(processIdentifier: pid)?.bundleIdentifier == nil && Date() < deadline {
  RunLoop.current.run(until: Date().addingTimeInterval(0.025))
}
guard
  let target = NSRunningApplication(processIdentifier: pid), target.executableURL?.path == args[2],
  target.bundleIdentifier == "app.evoninfer.studio", AXIsProcessTrusted()
else { exit(2) }
let app = AXUIElementCreateApplication(pid)
_ = target.activate(options: [])
func get(_ e: AXUIElement, _ k: String) -> CFTypeRef? {
  var v: CFTypeRef?
  AXUIElementCopyAttributeValue(e, k as CFString, &v)
  return v
}
var lines = [[String]]()
var targets = [AXUIElement]()
func walk(_ e: AXUIElement, _ d: Int) {
  guard d < 55, targets.count < 500 else { return }
  let a = ["AXRole", "AXTitle", "AXDescription", "AXValue", "AXHelp", "AXPlaceholderValue"].map {
    get(e, $0) as? String ?? ""
  }
  if !a.dropFirst().joined().isEmpty || a.first == "AXTextArea" {
    lines.append(a)
    targets.append(e)
  }
  for child in get(e, "AXChildren") as? [AXUIElement] ?? [] { walk(child, d + 1) }
}
while let line = readLine(), !target.isTerminated {
  autoreleasepool {
    lines = []
    targets = []
    for w in get(app, "AXWindows") as? [AXUIElement] ?? [] { walk(w, 0) }
    if line.hasPrefix("type ") {
      if let i = lines.firstIndex(where: { $0.first == "AXTextArea" }),
        NSRunningApplication(processIdentifier: pid)?.isActive == true
      {
        let e = targets[i]
        AXUIElementSetAttributeValue(e, "AXFocused" as CFString, kCFBooleanTrue)
        let msg = String(line.dropFirst(5))
        for ch in msg {
          var a = Array(String(ch).utf16)
          let down = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: true)!
          down.keyboardSetUnicodeString(stringLength: a.count, unicodeString: &a)
          down.postToPid(pid)
          CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: false)?.postToPid(pid)
          usleep(3000)
        }
      }
    }
    if line == "submit",
      let i = lines.firstIndex(where: { $0.first == "AXButton" && $0.contains("Send message") })
    {
      AXUIElementPerformAction(targets[i], "AXPress" as CFString)
    }
    if line == "snap" {
      if let w =
        (CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]])?
        .first(where: {
          ($0["kCGWindowOwnerPID"] as? Int32) == pid && ($0["kCGWindowLayer"] as? Int) == 0
        })
      {
        lines.append(["Window", String(w["kCGWindowNumber"] as! Int)])
      }
    }
    print(String(data: try! JSONSerialization.data(withJSONObject: lines), encoding: .utf8)!)
    fflush(stdout)
  }
}
