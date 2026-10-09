import AppKit
import ApplicationServices
import Darwin
import Foundation
import ScreenCaptureKit

let serviceProtocol = "morpheus-computer-use-service"
let serviceProtocolVersion = 1

func json(_ value: Any) {
  let data = try! JSONSerialization.data(withJSONObject: mcpJsonValue(value), options: [])
  FileHandle.standardOutput.write(data)
  FileHandle.standardOutput.write("\n".data(using: .utf8)!)
}

func error(_ message: String) -> Never {
  json(["ok": false, "error": message])
  exit(1)
}

var injectedPayload: [String: Any]? = nil

extension Array where Element == String {
  func withCStringArray<Result>(_ body: ([UnsafeMutablePointer<CChar>?]) -> Result) -> Result {
    var cStrings = map { strdup($0) }
    cStrings.append(nil)
    defer {
      for pointer in cStrings {
        if let pointer = pointer {
          free(pointer)
        }
      }
    }
    return body(cStrings)
  }
}

func executableURL() -> URL {
  if let url = Bundle.main.executableURL {
    return url
  }
  return URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
}

func helperBundlePaths() -> (
  executable: URL,
  contents: URL,
  bundle: URL,
  resources: URL,
  server: URL
) {
  let executable = executableURL()
  let contents = executable.deletingLastPathComponent().deletingLastPathComponent()
  let bundle = contents.deletingLastPathComponent()
  let resources = contents.appendingPathComponent("Resources")
  return (
    executable: executable,
    contents: contents,
    bundle: bundle,
    resources: resources,
    server: resources.appendingPathComponent("server")
  )
}

func trim(_ value: String) -> String {
  return value.trimmingCharacters(in: .whitespacesAndNewlines)
}

func payloadElectronPath(paths: (
  executable: URL,
  contents: URL,
  bundle: URL,
  resources: URL,
  server: URL
)) -> String {
  let configured = paths.resources.appendingPathComponent("payload-electron-path")
  if let value = try? String(contentsOf: configured, encoding: .utf8) {
    let trimmed = trim(value)
    if !trimmed.isEmpty {
      return trimmed
    }
  }
  return paths.contents
    .appendingPathComponent("../../../../MacOS/Root Worker Runtime")
    .standardizedFileURL
    .path
}

func launchMcpServerIfAvailable() -> Bool {
  let paths = helperBundlePaths()
  guard paths.bundle.pathExtension == "app",
    paths.contents.lastPathComponent == "Contents"
  else {
    return false
  }
  runMcpServer()
  return true
}

func defaultServiceSocketPath() -> String {
  let tmp = ProcessInfo.processInfo.environment["TMPDIR"] ?? NSTemporaryDirectory()
  return URL(fileURLWithPath: tmp, isDirectory: true)
    .appendingPathComponent("morpheus-computer-use-service-\(getuid())")
    .appendingPathComponent("service.sock")
    .path
}

func payload() -> [String: Any] {
  if let injectedPayload = injectedPayload {
    return injectedPayload
  }
  guard CommandLine.arguments.count > 2 else { return [:] }
  guard let data = Data(base64Encoded: CommandLine.arguments[2]) else {
    error("Invalid payload encoding")
  }
  guard
    let decoded = try? JSONSerialization.jsonObject(with: data),
    let object = decoded as? [String: Any]
  else {
    error("Invalid payload JSON")
  }
  return object
}

func ipcRequest(_ path: String) -> (command: String, payload: [String: Any]) {
  guard let data = FileManager.default.contents(atPath: path) else {
    error("IPC request file is unavailable")
  }
  guard
    let decoded = try? JSONSerialization.jsonObject(with: data),
    let object = decoded as? [String: Any],
    let command = object["command"] as? String
  else {
    error("Invalid IPC request")
  }
  return (command: command, payload: (object["payload"] as? [String: Any]) ?? [:])
}

func redirectStandardOutput(to path: String) {
  FileManager.default.createFile(atPath: path, contents: nil)
  guard freopen(path, "w", stdout) != nil else {
    error("Could not open IPC response file")
  }
}

func writeServiceJSON(_ value: [String: Any], to fd: Int32) {
  guard let data = try? JSONSerialization.data(withJSONObject: value, options: []) else {
    return
  }
  data.withUnsafeBytes { buffer in
    if let base = buffer.baseAddress {
      _ = Darwin.write(fd, base, data.count)
    }
  }
  "\n".data(using: .utf8)!.withUnsafeBytes { buffer in
    if let base = buffer.baseAddress {
      _ = Darwin.write(fd, base, 1)
    }
  }
}

func readServiceLine(from fd: Int32) -> String? {
  var bytes: [UInt8] = []
  var buffer = [UInt8](repeating: 0, count: 4096)
  while true {
    let count = Darwin.read(fd, &buffer, buffer.count)
    if count <= 0 {
      return bytes.isEmpty ? nil : String(bytes: bytes, encoding: .utf8)
    }
    if let newline = buffer[..<count].firstIndex(of: 10) {
      bytes.append(contentsOf: buffer[..<newline])
      return String(bytes: bytes, encoding: .utf8)
    }
    bytes.append(contentsOf: buffer[..<count])
    if bytes.count > 1024 * 1024 {
      return nil
    }
  }
}

func serviceIdentity() -> [String: Any] {
  let paths = helperBundlePaths()
  return [
    "protocol": serviceProtocol,
    "protocolVersion": serviceProtocolVersion,
    "bundlePath": paths.bundle.path,
    "executablePath": paths.executable.path,
    "payloadElectronPath": payloadElectronPath(paths: paths),
  ]
}

func serviceIdentityMatches(_ expected: [String: Any]?) -> Bool {
  guard let expected = expected else {
    return true
  }
  let identity = serviceIdentity()
  for key in ["bundlePath", "executablePath", "payloadElectronPath"] {
    if let value = expected[key] as? String,
      let actual = identity[key] as? String,
      URL(fileURLWithPath: value).standardizedFileURL.path != URL(fileURLWithPath: actual).standardizedFileURL.path
    {
      return false
    }
  }
  if let version = expected["protocolVersion"] as? Int, version != serviceProtocolVersion {
    return false
  }
  return true
}

func sockaddrForUnixPath(_ path: String) -> sockaddr_un {
  var address = sockaddr_un()
  address.sun_family = sa_family_t(AF_UNIX)
  let maxLength = MemoryLayout.size(ofValue: address.sun_path)
  path.withCString { source in
    withUnsafeMutablePointer(to: &address.sun_path) { pointer in
      pointer.withMemoryRebound(to: CChar.self, capacity: maxLength) { destination in
        strncpy(destination, source, maxLength - 1)
        destination[maxLength - 1] = 0
      }
    }
  }
  return address
}

func redirectStandardOutputToFileDescriptor(_ fd: Int32, _ body: () -> Void) {
  fflush(stdout)
  let previous = dup(STDOUT_FILENO)
  guard previous >= 0 else {
    writeServiceJSON(["ok": false, "error": "Could not duplicate stdout"], to: fd)
    return
  }
  dup2(fd, STDOUT_FILENO)
  body()
  fflush(stdout)
  dup2(previous, STDOUT_FILENO)
  close(previous)
}

func handleServiceConnection(_ fd: Int32) -> Bool {
  defer { close(fd) }
  guard
    let line = readServiceLine(from: fd),
    let data = line.data(using: .utf8),
    let decoded = try? JSONSerialization.jsonObject(with: data),
    let object = decoded as? [String: Any],
    let command = object["command"] as? String
  else {
    writeServiceJSON(["ok": false, "error": "Invalid Computer Use service request"], to: fd)
    return true
  }
  let requestId = object["id"] as? String
  func envelope(_ body: [String: Any]) -> [String: Any] {
    var response = body
    if let requestId = requestId {
      response["id"] = requestId
    }
    return response
  }
  guard object["protocol"] as? String == serviceProtocol,
    object["protocolVersion"] as? Int == serviceProtocolVersion
  else {
    writeServiceJSON(envelope([
      "ok": false,
      "code": "service_protocol_mismatch",
      "error": "Computer Use service protocol mismatch",
      "identity": serviceIdentity(),
    ]), to: fd)
    return true
  }
  if !serviceIdentityMatches(object["expected"] as? [String: Any]) {
    writeServiceJSON(envelope([
      "ok": false,
      "code": "service_identity_mismatch",
      "error": "Computer Use service identity mismatch",
      "identity": serviceIdentity(),
    ]), to: fd)
    return true
  }
  if command == "status" {
    writeServiceJSON(envelope([
      "ok": true,
      "status": "ready",
      "identity": serviceIdentity(),
    ]), to: fd)
    return true
  }
  if command == "shutdown" {
    writeServiceJSON(envelope(["ok": true, "status": "stopping"]), to: fd)
    return false
  }
  injectedPayload = (object["payload"] as? [String: Any]) ?? [:]
  redirectStandardOutputToFileDescriptor(fd) {
    dispatch(command, injectedPayload ?? [:])
  }
  injectedPayload = nil
  return true
}

func runService(socketPath: String) -> Never {
  let directory = URL(fileURLWithPath: socketPath).deletingLastPathComponent()
  do {
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true, attributes: nil)
    try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path)
  } catch let directoryError {
    error("Could not prepare Computer Use service socket directory: \(directoryError.localizedDescription)")
  }
  unlink(socketPath)
  let listener = socket(AF_UNIX, SOCK_STREAM, 0)
  guard listener >= 0 else {
    error("Could not create Computer Use service socket: \(String(cString: strerror(errno)))")
  }
  var address = sockaddrForUnixPath(socketPath)
  let bindResult = withUnsafePointer(to: &address) { pointer in
    pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { socketAddress in
      Darwin.bind(listener, socketAddress, socklen_t(MemoryLayout<sockaddr_un>.size))
    }
  }
  guard bindResult == 0 else {
    error("Could not bind Computer Use service socket: \(String(cString: strerror(errno)))")
  }
  chmod(socketPath, 0o600)
  guard listen(listener, 16) == 0 else {
    error("Could not listen on Computer Use service socket: \(String(cString: strerror(errno)))")
  }
  while true {
    let client = accept(listener, nil, nil)
    if client < 0 {
      continue
    }
    if !handleServiceConnection(client) {
      close(listener)
      unlink(socketPath)
      exit(0)
    }
  }
}

func number(_ value: Any?) -> Double? {
  if let value = value as? Double { return value }
  if let value = value as? Int { return Double(value) }
  if let value = value as? NSNumber { return value.doubleValue }
  if let value = value as? String { return Double(value) }
  return nil
}

func pointFromPayload(_ object: [String: Any]) -> CGPoint {
  guard let x = number(object["x"]), let y = number(object["y"]) else {
    error("Action requires x and y")
  }
  return CGPoint(x: x, y: y)
}

func pointFromNestedPayload(_ object: [String: Any], _ key: String) -> CGPoint {
  guard let nested = object[key] as? [String: Any] else {
    error("Action requires \(key) point")
  }
  guard let x = number(nested["x"]), let y = number(nested["y"]) else {
    error("Action requires \(key).x and \(key).y")
  }
  return CGPoint(x: x, y: y)
}

func axString(_ element: AXUIElement, _ attribute: String) -> String? {
  var value: CFTypeRef?
  if AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success {
    return value as? String
  }
  return nil
}

func axPoint(_ element: AXUIElement, _ attribute: String) -> [String: Double]? {
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else {
    return nil
  }
  var point = CGPoint.zero
  guard let axValue = value, AXValueGetValue(axValue as! AXValue, .cgPoint, &point) else {
    return nil
  }
  return ["x": point.x, "y": point.y]
}

func axSize(_ element: AXUIElement, _ attribute: String) -> [String: Double]? {
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else {
    return nil
  }
  var size = CGSize.zero
  guard let axValue = value, AXValueGetValue(axValue as! AXValue, .cgSize, &size) else {
    return nil
  }
  return ["width": size.width, "height": size.height]
}

func axRect(_ element: AXUIElement) -> [String: Double]? {
  guard
    let position = axPoint(element, kAXPositionAttribute),
    let size = axSize(element, kAXSizeAttribute),
    let x = position["x"],
    let y = position["y"],
    let width = size["width"],
    let height = size["height"],
    width > 0,
    height > 0
  else {
    return nil
  }
  return ["x": x, "y": y, "width": width, "height": height]
}

func axAttributeSettable(_ element: AXUIElement, _ attribute: String) -> Bool {
  var settable = DarwinBoolean(false)
  return AXUIElementIsAttributeSettable(element, attribute as CFString, &settable) == .success &&
    settable.boolValue
}

func axWritable(_ element: AXUIElement, role: String?) -> Bool {
  let writableRoles = Set(["AXComboBox", "AXSearchField", "AXTextArea", "AXTextField"])
  return writableRoles.contains(role ?? "") && axAttributeSettable(element, kAXValueAttribute)
}

func axPressable(_ element: AXUIElement) -> Bool {
  var value: CFArray?
  guard AXUIElementCopyActionNames(element, &value) == .success,
        let actions = value as? [String] else {
    return false
  }
  return actions.contains(kAXPressAction)
}

func axBool(_ element: AXUIElement, _ attribute: String) -> Bool? {
  var value: CFTypeRef?
  if AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success {
    return value as? Bool
  }
  return nil
}

func windowSummary(_ window: AXUIElement, pid: pid_t? = nil) -> [String: Any] {
  var result: [String: Any] = [:]
  result["title"] = axString(window, kAXTitleAttribute)
  result["role"] = axString(window, kAXRoleAttribute)
  result["subrole"] = axString(window, kAXSubroleAttribute)
  result["position"] = axPoint(window, kAXPositionAttribute)
  result["size"] = axSize(window, kAXSizeAttribute)
  if let pid = pid, let windowId = windowIdentifier(pid: pid, summary: result) {
    result["windowId"] = windowId
  }
  return result
}

func focusedWindowElement(pid: pid_t) -> AXUIElement? {
  let app = AXUIElementCreateApplication(pid)
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(app, kAXFocusedWindowAttribute as CFString, &value) == .success else {
    return nil
  }
  return (value as! AXUIElement)
}

func mainWindowElement(pid: pid_t) -> AXUIElement? {
  let app = AXUIElementCreateApplication(pid)
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(app, kAXMainWindowAttribute as CFString, &value) == .success else {
    return nil
  }
  return (value as! AXUIElement)
}

func windowElements(pid: pid_t) -> [AXUIElement] {
  let app = AXUIElementCreateApplication(pid)
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &value) == .success else {
    return []
  }
  return value as? [AXUIElement] ?? []
}

func sameAxElement(_ left: AXUIElement?, _ right: AXUIElement) -> Bool {
  guard let left = left else {
    return false
  }
  return CFEqual(left, right)
}

struct WindowSelection {
  let element: AXUIElement
  let summary: [String: Any]
  let source: String
  let candidateCount: Int
  let transientCandidateCount: Int
}

func preferredWindowCandidateIndex(
  summaries: [[String: Any]],
  focusedIndex: Int?,
  mainIndex: Int?,
  explicitWindowId: Int?
) -> (index: Int, source: String, transientCandidateCount: Int)? {
  guard !summaries.isEmpty else {
    return nil
  }
  let transientCandidateCount = summaries.filter { summary in
    let subrole = summary["subrole"] as? String
    let size = summary["size"] as? [String: Double]
    let width = size?["width"] ?? 0
    let height = size?["height"] ?? 0
    let isTiny = width < 120 || height < 80 || (width * height) < 20_000
    return isTiny || ((subrole == "AXDialog" || subrole == "AXSystemDialog") && subrole != "AXStandardWindow")
  }.count
  if let explicitWindowId = explicitWindowId {
    guard let index = summaries.firstIndex(where: {
      Int(number($0["windowId"]) ?? -1) == explicitWindowId
    }) else {
      return nil
    }
    return (index, "explicit-window-id", transientCandidateCount)
  }
  let ranked = summaries.enumerated().map { index, summary -> (index: Int, score: Double, source: String) in
    let role = summary["role"] as? String
    let subrole = summary["subrole"] as? String
    let size = summary["size"] as? [String: Double]
    let width = size?["width"] ?? 0
    let height = size?["height"] ?? 0
    let area = width * height
    let isTiny = width < 120 || height < 80 || area < 20_000
    let isDialog = subrole == "AXDialog" || subrole == "AXSystemDialog"
    var score = min(area / 10_000, 200)
    var source = "ranked"
    if focusedIndex == index {
      score += 1_000
      source = "focused-window"
    }
    if mainIndex == index {
      score += 800
      if focusedIndex != index { source = "main-window" }
    }
    if subrole == "AXStandardWindow" {
      score += 400
    }
    if role == "AXWindow" {
      score += 80
    }
    if let title = summary["title"] as? String, !title.isEmpty {
      score += 40
    }
    if summary["minimized"] as? Bool == false {
      score += 40
    }
    if isTiny {
      score -= 1_500
    }
    if isDialog && isTiny {
      score -= 500
    }
    return (index, score, source)
  }
  let selected = ranked.sorted {
    if $0.score != $1.score {
      return $0.score > $1.score
    }
    return $0.index < $1.index
  }.first!
  return (selected.index, selected.source, transientCandidateCount)
}

func preferredWindow(pid: pid_t, explicitWindowId: Int? = nil) -> WindowSelection? {
  let windows = windowElements(pid: pid)
  guard !windows.isEmpty else {
    return nil
  }
  let focused = focusedWindowElement(pid: pid)
  let main = mainWindowElement(pid: pid)
  let summaries = windows.map { window -> [String: Any] in
    var summary = windowSummary(window, pid: pid)
    summary["minimized"] = axBool(window, kAXMinimizedAttribute)
    return summary
  }
  let focusedIndex = windows.firstIndex(where: { sameAxElement(focused, $0) })
  let mainIndex = windows.firstIndex(where: { sameAxElement(main, $0) })
  guard let selected = preferredWindowCandidateIndex(
    summaries: summaries,
    focusedIndex: focusedIndex,
    mainIndex: mainIndex,
    explicitWindowId: explicitWindowId
  ) else {
    return nil
  }
  return WindowSelection(
    element: windows[selected.index],
    summary: summaries[selected.index],
    source: selected.source,
    candidateCount: windows.count,
    transientCandidateCount: selected.transientCandidateCount
  )
}

func windowIdentifier(pid: pid_t, summary: [String: Any]) -> Int? {
  guard
    let info = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
      as? [[String: Any]]
  else {
    return nil
  }
  let title = summary["title"] as? String
  let position = summary["position"] as? [String: Double]
  let size = summary["size"] as? [String: Double]
  let candidates = info.filter { item in
    guard Int32(number(item[kCGWindowOwnerPID as String]) ?? -1) == pid else {
      return false
    }
    if let title = title, !title.isEmpty,
       let windowName = item[kCGWindowName as String] as? String,
       !windowName.isEmpty,
       windowName != title {
      return false
    }
    guard
      let bounds = item[kCGWindowBounds as String] as? [String: Any],
      let x = number(bounds["X"]),
      let y = number(bounds["Y"]),
      let width = number(bounds["Width"]),
      let height = number(bounds["Height"])
    else {
      return true
    }
    if
      let px = position?["x"],
      let py = position?["y"],
      let sw = size?["width"],
      let sh = size?["height"] {
      return abs(px - x) < 2 && abs(py - y) < 2 && abs(sw - width) < 2 && abs(sh - height) < 2
    }
    return true
  }
  guard candidates.count == 1 else {
    return nil
  }
  guard let windowId = number(candidates[0][kCGWindowNumber as String]) else {
    return nil
  }
  return Int(windowId)
}

func axChildren(_ element: AXUIElement) -> [AXUIElement] {
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &value) == .success else {
    return []
  }
  return value as? [AXUIElement] ?? []
}

func boundedText(_ value: String?, _ maxLength: Int = 160) -> String? {
  guard let value = value else {
    return nil
  }
  let trimmed = value
    .components(separatedBy: .whitespacesAndNewlines)
    .filter { !$0.isEmpty }
    .joined(separator: " ")
  guard !trimmed.isEmpty else {
    return nil
  }
  if trimmed.count <= maxLength {
    return trimmed
  }
  return String(trimmed.prefix(maxLength - 1)) + "…"
}

func axElementCandidate(_ element: AXUIElement) -> [String: Any]? {
  let role = axString(element, kAXRoleAttribute)
  let subrole = axString(element, kAXSubroleAttribute)
  let title = boundedText(axString(element, kAXTitleAttribute))
  let value = boundedText(axString(element, kAXValueAttribute))
  let description = boundedText(axString(element, kAXDescriptionAttribute))
  let includedRoles = Set([
    "AXButton",
    "AXCheckBox",
    "AXComboBox",
    "AXLink",
    "AXMenuButton",
    "AXPopUpButton",
    "AXRadioButton",
    "AXSearchField",
    "AXStaticText",
    "AXTextArea",
    "AXTextField",
  ])
  guard title != nil || value != nil || description != nil || includedRoles.contains(role ?? "") else {
    return nil
  }
  guard let bounds = axRect(element) else {
    return nil
  }
  let center: [String: Double] = [
    "x": (bounds["x"] ?? 0) + ((bounds["width"] ?? 0) / 2),
    "y": (bounds["y"] ?? 0) + ((bounds["height"] ?? 0) / 2),
  ]
  var result: [String: Any] = [
    "bounds": bounds,
    "center": center,
    "confidence": 0.85,
    "source": "macos-accessibility",
    "pressable": axPressable(element),
    "writable": axWritable(element, role: role),
  ]
  result["role"] = role
  result["subrole"] = subrole
  result["title"] = title
  result["value"] = value
  result["description"] = description
  return result
}

func accessibilityElements(window: AXUIElement, limit: Int) -> (elements: [[String: Any]], limitations: [[String: String]]) {
  guard limit > 0 else {
    return ([], [[
      "code": "accessibility-elements-truncated",
      "message": "Accessibility element output limit is 0; no candidates were returned.",
    ]])
  }
  var result: [[String: Any]] = []
  var limitations: [[String: String]] = []
  var queue: [(AXUIElement, Int)] = [(window, 0)]
  var visited = 0
  while !queue.isEmpty && visited < 600 {
    let (element, depth) = queue.removeFirst()
    visited += 1
    if let candidate = axElementCandidate(element) {
      if result.count >= limit {
        limitations.append([
          "code": "accessibility-elements-truncated",
          "message": "Accessibility element output reached the configured candidate limit before traversal completed.",
        ])
        break
      }
      result.append(candidate)
    }
    if depth >= 6 {
      continue
    }
    for child in axChildren(element).prefix(80) {
      queue.append((child, depth + 1))
    }
  }
  if visited >= 600 && !queue.isEmpty {
    limitations.append([
      "code": "accessibility-traversal-truncated",
      "message": "Accessibility traversal reached the safety visit cap before exhausting the target window tree.",
    ])
  }
  return (result, limitations)
}

func textMatchHaystack(_ element: AXUIElement) -> String {
  return [
    axString(element, kAXTitleAttribute),
    axString(element, kAXValueAttribute),
    axString(element, kAXDescriptionAttribute),
  ]
    .compactMap { $0 }
    .joined(separator: " ")
    .lowercased()
}

func matchingWritableElements(window: AXUIElement, query: String, limit: Int) -> (matches: [(AXUIElement, [String: Any])], truncated: Bool) {
  var matches: [(AXUIElement, [String: Any])] = []
  var queue: [(AXUIElement, Int)] = [(window, 0)]
  var visited = 0
  let normalizedQuery = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  while !queue.isEmpty && visited < 600 {
    let (element, depth) = queue.removeFirst()
    visited += 1
    if textMatchHaystack(element).contains(normalizedQuery),
       let candidate = axElementCandidate(element),
       candidate["writable"] as? Bool == true {
      if matches.count >= limit {
        return (matches, true)
      }
      matches.append((element, candidate))
    }
    if depth >= 6 {
      continue
    }
    for child in axChildren(element).prefix(80) {
      queue.append((child, depth + 1))
    }
  }
  return (matches, visited >= 600 && !queue.isEmpty)
}

func matchingPressableElements(window: AXUIElement, query: String, limit: Int) -> (matches: [(AXUIElement, [String: Any])], truncated: Bool) {
  var matches: [(AXUIElement, [String: Any])] = []
  var queue: [(AXUIElement, Int)] = [(window, 0)]
  var visited = 0
  let normalizedQuery = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  while !queue.isEmpty && visited < 600 {
    let (element, depth) = queue.removeFirst()
    visited += 1
    if textMatchHaystack(element).contains(normalizedQuery),
       axPressable(element),
       let candidate = axElementCandidate(element) {
      if matches.count >= limit {
        return (matches, true)
      }
      matches.append((element, candidate))
    }
    if depth >= 6 {
      continue
    }
    for child in axChildren(element).prefix(80) {
      queue.append((child, depth + 1))
    }
  }
  return (matches, visited >= 600 && !queue.isEmpty)
}

func appSummary(
  _ app: NSRunningApplication,
  trusted: Bool,
  frontmost: Bool,
  explicitWindowId: Int? = nil
) -> [String: Any] {
  var result: [String: Any] = [:]
  result["name"] = app.localizedName
  result["bundleIdentifier"] = app.bundleIdentifier
  result["processIdentifier"] = Int(app.processIdentifier)
  result["frontmost"] = frontmost
  if trusted, let selected = preferredWindow(pid: app.processIdentifier, explicitWindowId: explicitWindowId) {
    result["window"] = selected.summary
    var windowSelection: [String: Any] = [
      "source": selected.source,
      "candidateCount": selected.candidateCount,
      "transientCandidateCount": selected.transientCandidateCount,
    ]
    if let explicitWindowId = explicitWindowId {
      windowSelection["explicitWindowId"] = explicitWindowId
    }
    result["windowSelection"] = windowSelection
  } else if trusted, let explicitWindowId = explicitWindowId {
    result["windowSelection"] = [
      "source": "explicit-window-id",
      "status": "not-found",
      "explicitWindowId": explicitWindowId,
    ]
  }
  return result
}

func appMatches(_ app: NSRunningApplication, _ identifier: String) -> Bool {
  let expected = identifier.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  guard !expected.isEmpty else { return false }
  return app.bundleIdentifier?.lowercased() == expected ||
    app.localizedName?.lowercased() == expected
}

func targetApplication(_ identifier: String?) -> NSRunningApplication? {
  guard let identifier = identifier else { return nil }
  return NSWorkspace.shared.runningApplications.first { app in
    appMatches(app, identifier)
  }
}

func accessibilityFocusedApplication() -> NSRunningApplication? {
  guard AXIsProcessTrusted() else {
    return nil
  }
  let systemWide = AXUIElementCreateSystemWide()
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(systemWide, kAXFocusedApplicationAttribute as CFString, &value) == .success,
    let focused = value else {
    return nil
  }
  var pid: pid_t = 0
  guard AXUIElementGetPid(focused as! AXUIElement, &pid) == .success else {
    return nil
  }
  return NSWorkspace.shared.runningApplications.first { $0.processIdentifier == pid }
}

struct FrontmostResolution {
  let app: NSRunningApplication?
  let evidence: [String: Any]
  let recipientProof: [String: Any]
  let interference: [String: Any]?
}

func compactRunningApp(_ app: NSRunningApplication?) -> Any {
  guard let app = app else {
    return NSNull()
  }
  var result: [String: Any] = [
    "processIdentifier": Int(app.processIdentifier),
    "activationPolicy": app.activationPolicy.rawValue,
  ]
  if let name = app.localizedName {
    result["name"] = name
  }
  if let bundleIdentifier = app.bundleIdentifier {
    result["bundleIdentifier"] = bundleIdentifier
  }
  return result
}

func canonicalAppFact(_ app: NSRunningApplication?) -> Any {
  guard let app = app else {
    return NSNull()
  }
  var result: [String: Any] = [:]
  if let name = app.localizedName {
    result["name"] = name
  }
  if let bundleIdentifier = app.bundleIdentifier {
    result["identifier"] = bundleIdentifier
  }
  return result
}

func canonicalAppFact(_ value: Any?) -> Any {
  guard let app = value as? [String: Any] else {
    return NSNull()
  }
  var result: [String: Any] = [:]
  if let name = app["name"] as? String {
    result["name"] = name
  }
  if let identifier = app["identifier"] as? String ??
    app["bundleIdentifier"] as? String {
    result["identifier"] = identifier
  }
  return result.isEmpty ? NSNull() : result
}

func canonicalAppMatchesTarget(_ value: Any?, target: String?) -> Bool {
  guard let target = target,
    let app = canonicalAppFact(value) as? [String: Any] else {
    return false
  }
  let expected = target.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  return [
    app["identifier"] as? String,
    app["name"] as? String,
  ]
    .compactMap { $0?.lowercased() }
    .contains(expected)
}

func canonicalWindowCategory(_ summary: [String: Any]?) -> String {
  guard let summary = summary else {
    return "unknown"
  }
  if let category = summary["category"] as? String,
    ["standard", "dialog", "transient", "unknown"].contains(category) {
    return category
  }
  let subrole = summary["subrole"] as? String
  let size = summary["size"] as? [String: Double]
  let width = size?["width"] ?? 0
  let height = size?["height"] ?? 0
  let hasDimensions = width > 0 && height > 0
  let isTiny = hasDimensions &&
    (width < 120 || height < 80 || (width * height) < 20_000)
  if isTiny {
    return "transient"
  }
  if subrole == "AXStandardWindow" {
    return "standard"
  }
  if subrole == "AXDialog" || subrole == "AXSystemDialog" {
    return "dialog"
  }
  return "unknown"
}

func canonicalWindowFact(_ summary: [String: Any]?) -> Any {
  guard let summary = summary else {
    return NSNull()
  }
  var result: [String: Any] = [
    "category": canonicalWindowCategory(summary),
  ]
  if let windowId = number(summary["id"] ?? summary["windowId"]).map(Int.init) {
    result["id"] = windowId
  }
  if let bounds = summary["bounds"] as? [String: Any] {
    result["bounds"] = bounds
  } else if
    let position = summary["position"] as? [String: Any],
    let size = summary["size"] as? [String: Any],
    let x = number(position["x"]),
    let y = number(position["y"]),
    let width = number(size["width"]),
    let height = number(size["height"])
  {
    result["bounds"] = [
      "x": x,
      "y": y,
      "width": width,
      "height": height,
    ]
  }
  return result
}

func canonicalRecipientProof(
  systemFocusedApp: NSRunningApplication?,
  systemFocusedWindow: [String: Any]?,
  workspaceApp: NSRunningApplication?,
  workspaceDirectFocusedWindow: [String: Any]?,
  workspaceIsRegular: Bool,
  sourcesAgree: Bool
) -> [String: Any] {
  var limitations: [[String: String]] = []
  let source: String
  let recipientApp: NSRunningApplication?
  let recipientWindow: [String: Any]?
  let verifiedBy: [String]
  var verified = false

  if let systemFocusedApp = systemFocusedApp {
    source = sourcesAgree
      ? "system-focused-application"
      : "conflicting-foreground-sources"
    recipientApp = systemFocusedApp
    recipientWindow = systemFocusedWindow
    verifiedBy = [
      "system-focused-application",
      "system-focused-window",
      "workspace-frontmost-application",
    ]
    if !sourcesAgree {
      limitations.append([
        "code": "foreground-source-conflict",
        "message": "The system focused application differs from the workspace frontmost application.",
      ])
    } else if !workspaceIsRegular {
      limitations.append([
        "code": "workspace-frontmost-not-regular",
        "message": "The workspace frontmost application is not a regular application.",
      ])
    } else if systemFocusedWindow == nil {
      limitations.append([
        "code": "system-focused-window-unavailable",
        "message": "The system focused application did not expose a focused window.",
      ])
    } else {
      verified = true
    }
  } else {
    source = workspaceIsRegular
      ? "workspace-frontmost-direct-focused-window"
      : "workspace-frontmost-unavailable"
    recipientApp = workspaceIsRegular ? workspaceApp : nil
    recipientWindow = workspaceIsRegular ? workspaceDirectFocusedWindow : nil
    verifiedBy = [
      "workspace-frontmost-application",
      "direct-application-focused-window",
    ]
    limitations.append([
      "code": "system-focused-application-unavailable",
      "message": "The system-wide focused application lookup was unavailable.",
    ])
    if !workspaceIsRegular {
      limitations.append([
        "code": "workspace-frontmost-not-regular",
        "message": "The workspace frontmost application is not a regular application.",
      ])
    } else if workspaceDirectFocusedWindow == nil {
      limitations.append([
        "code": "direct-focused-window-unavailable",
        "message": "The workspace frontmost application did not expose a direct focused window.",
      ])
    } else {
      verified = true
    }
  }

  return [
    "kind": "keyboard-recipient",
    "verified": verified,
    "source": source,
    "application": canonicalAppFact(recipientApp),
    "window": canonicalWindowFact(recipientWindow),
    "verifiedBy": verifiedBy,
    "limitations": limitations,
  ]
}

func resolvedFrontmost() -> FrontmostResolution {
  let workspace = NSWorkspace.shared.frontmostApplication
  let focused = accessibilityFocusedApplication()
  let workspaceIsRegular = workspace?.activationPolicy == .regular
  let matches = focused != nil &&
    workspace != nil &&
    focused?.processIdentifier == workspace?.processIdentifier
  var focusedWindowSummary: [String: Any]? = nil
  if let focused = focused,
    let focusedWindow = focusedWindowElement(pid: focused.processIdentifier) {
    focusedWindowSummary = windowSummary(focusedWindow, pid: focused.processIdentifier)
  }
  var workspaceDirectFocusedWindow: [String: Any]? = nil
  if focused == nil,
    workspaceIsRegular,
    let workspace = workspace,
    let focusedWindow = focusedWindowElement(pid: workspace.processIdentifier) {
    workspaceDirectFocusedWindow = windowSummary(
      focusedWindow,
      pid: workspace.processIdentifier
    )
  }
  let recipientProof = canonicalRecipientProof(
    systemFocusedApp: focused,
    systemFocusedWindow: focusedWindowSummary,
    workspaceApp: workspace,
    workspaceDirectFocusedWindow: workspaceDirectFocusedWindow,
    workspaceIsRegular: workspaceIsRegular,
    sourcesAgree: matches
  )
  let resolved: NSRunningApplication?
  if focused != nil {
    resolved = matches && workspaceIsRegular ? focused : nil
  } else {
    resolved = workspaceIsRegular ? workspace : nil
  }
  let evidence: [String: Any] = [
    "source": focused == nil
      ? "workspace-frontmost-application"
      : "system-focused-application",
    "resolvedApp": compactRunningApp(resolved),
    "accessibilityFocusedApp": compactRunningApp(focused),
    "accessibilityFocusedWindow": focusedWindowSummary as Any,
    "workspaceFrontmostApp": compactRunningApp(workspace),
    "workspaceDirectFocusedWindow": workspaceDirectFocusedWindow as Any,
    "workspaceFrontmostIsRegular": workspaceIsRegular,
    "systemFocusedApplicationLookup": focused == nil ? "unavailable" : "available",
    "sourcesAgree": matches,
  ]
  let interference: [String: Any]?
  if focused != nil && !matches {
    interference = [
      "code": "frontmost-source-mismatch",
      "message": "The workspace frontmost application differs from the system focused application.",
      "transientSystemOverlay": !workspaceIsRegular,
      "workspaceFrontmostApp": compactRunningApp(workspace),
      "inputRecipientApp": compactRunningApp(focused),
    ]
  } else if !workspaceIsRegular {
    interference = [
      "code": "workspace-frontmost-not-regular",
      "message": "The workspace frontmost application is not a regular application.",
      "transientSystemOverlay": true,
      "workspaceFrontmostApp": compactRunningApp(workspace),
      "inputRecipientApp": NSNull(),
    ]
  } else {
    interference = nil
  }
  return FrontmostResolution(
    app: resolved,
    evidence: evidence,
    recipientProof: recipientProof,
    interference: interference
  )
}

func resolvedFrontmostApplication() -> NSRunningApplication? {
  resolvedFrontmost().app
}

func observe(_ object: [String: Any]) {
  let trusted = AXIsProcessTrusted()
  let includePerception = (object["includePerception"] as? Bool) ?? true
  let perceptionLimit = min(max(Int(number(object["perceptionLimit"]) ?? 40), 0), 80)
  let cursor = CGEvent(source: nil)?.location ?? CGPoint.zero
  let frontmostResolution = resolvedFrontmost()
  let frontmost = frontmostResolution.app
  var frontmostApp: [String: Any] = [:]
  if let app = frontmost {
    frontmostApp = appSummary(app, trusted: trusted, frontmost: true)
  }
  let targetIdentifier = object["targetApp"] as? String
  let targetWindowId = number(object["targetWindowId"]).map(Int.init)
  let target = targetApplication(targetIdentifier)
  var targetApp: [String: Any]? = nil
  var targetVisibility = "unknown"
  if let target = target {
    let isFrontmost = frontmost?.processIdentifier == target.processIdentifier
    targetApp = appSummary(target, trusted: trusted, frontmost: isFrontmost, explicitWindowId: targetWindowId)
    targetVisibility = isFrontmost ? "frontmost" : "background"
  } else if targetIdentifier == nil, let app = frontmost {
    targetApp = appSummary(app, trusted: trusted, frontmost: true)
    targetVisibility = "frontmost"
  } else if let targetIdentifier = targetIdentifier, let app = frontmost, appMatches(app, targetIdentifier) {
    targetApp = appSummary(app, trusted: trusted, frontmost: true)
    targetVisibility = "frontmost"
  }
  var response: [String: Any] = [
    "ok": true,
    "cursor": ["x": cursor.x, "y": cursor.y],
    "systemCursor": ["x": cursor.x, "y": cursor.y],
    "activeApp": frontmostApp,
    "frontmostApp": frontmostApp,
    "frontmostEvidence": frontmostResolution.evidence,
    "recipientProof": frontmostResolution.recipientProof,
    "targetVisibility": targetVisibility,
    "accessibilityTrusted": trusted,
  ]
  if let targetApp = targetApp {
    response["targetApp"] = targetApp
  }
  if let targetWindowId = targetWindowId {
    response["targetWindowId"] = targetWindowId
  }
  if let interference = frontmostResolution.interference {
    response["interference"] = interference
  }
  let limitations: [[String: String]] = []
  var perception: [String: Any] = [
    "enabled": includePerception,
    "source": "macos-accessibility",
    "limit": perceptionLimit,
    "accessibilityElements": [],
    "limitations": [],
  ]
  var perceptionLimitations: [[String: String]] = []
  if !includePerception {
    perceptionLimitations.append([
      "code": "perception-disabled",
      "message": "Perception extraction was disabled for this observation.",
    ])
  } else if !trusted {
    perceptionLimitations.append([
      "code": "accessibility-permission-required",
      "message": "Accessibility permission is required for AX element extraction.",
    ])
  } else if targetVisibility != "frontmost" && targetVisibility != "background" {
    perceptionLimitations.append([
      "code": "target-unavailable",
      "message": "Target window crop and AX element extraction require a resolved target app.",
    ])
  } else if
    let app = targetVisibility == "background" ? target : frontmost,
    let window = preferredWindow(pid: app.processIdentifier, explicitWindowId: targetWindowId)?.element {
    if let bounds = axRect(window) {
      perception["windowCrop"] = [
        "source": "target-window",
        "coordinateSpace": "screen",
        "bounds": bounds,
      ]
    } else {
      perceptionLimitations.append([
        "code": "target-window-bounds-unavailable",
        "message": "Target window bounds were not available for crop metadata.",
      ])
    }
    let extracted = accessibilityElements(window: window, limit: perceptionLimit)
    perception["accessibilityElements"] = extracted.elements
    perceptionLimitations.append(contentsOf: extracted.limitations)
  } else {
    perceptionLimitations.append([
      "code": targetWindowId == nil ? "target-window-unavailable" : "explicit-target-window-unavailable",
      "message": targetWindowId == nil
        ? "The target window was not available through Accessibility."
        : "The explicitly targeted window id was not available through Accessibility; no fallback window was selected.",
    ])
  }
  perception["limitations"] = perceptionLimitations
  response["perception"] = perception
  if !limitations.isEmpty {
    response["limitations"] = limitations
  }
  json(response)
}

func activate(_ object: [String: Any]) {
  guard let targetIdentifier = object["targetApp"] as? String else {
    error("Activate requires targetApp")
  }
  guard let target = targetApplication(targetIdentifier) else {
    error("Target app \(targetIdentifier) is not running")
  }
  let requested = target.activate(options: [.activateIgnoringOtherApps])
  let trusted = AXIsProcessTrusted()
  var waitedMs = 0
  var frontmostResolution = resolvedFrontmost()
  var frontmost = frontmostResolution.app
  while frontmost?.processIdentifier != target.processIdentifier && waitedMs < 1_000 {
    usleep(50_000)
    waitedMs += 50
    frontmostResolution = resolvedFrontmost()
    frontmost = frontmostResolution.app
  }
  let activated = frontmost?.processIdentifier == target.processIdentifier
  var response: [String: Any] = [
    "ok": true,
    "activated": requested && activated,
    "waitedMs": waitedMs,
    "targetApp": appSummary(target, trusted: trusted, frontmost: activated),
    "frontmostEvidence": frontmostResolution.evidence,
    "recipientProof": frontmostResolution.recipientProof,
  ]
  if let frontmost = frontmost {
    response["frontmostApp"] = appSummary(frontmost, trusted: trusted, frontmost: true)
  }
  if !requested {
    response["reason"] = "macOS declined target app activation"
  } else if !activated {
    response["reason"] = "Target app did not become frontmost after activation"
  }
  if let interference = frontmostResolution.interference {
    response["interference"] = interference
  }
  json(response)
}

func postMouse(_ type: CGEventType, _ point: CGPoint, button: CGMouseButton = .left, clickState: Int64 = 1) {
  let event = CGEvent(
    mouseEventSource: nil,
    mouseType: type,
    mouseCursorPosition: point,
    mouseButton: button
  )
  event?.setIntegerValueField(.mouseEventClickState, value: clickState)
  event?.post(tap: .cghidEventTap)
}

func currentCursor() -> CGPoint {
  CGEvent(source: nil)?.location ?? CGPoint.zero
}

func restoreCursorIfNeeded(_ before: CGPoint) -> (Bool, CGPoint) {
  let current = currentCursor()
  var restored = false
  if abs(current.x - before.x) > 0.5 || abs(current.y - before.y) > 0.5 {
    CGWarpMouseCursorPosition(before)
    restored = true
  }
  return (restored, currentCursor())
}

func cursorEvidence(_ before: CGPoint, _ restored: Bool, _ after: CGPoint) -> [String: Any] {
  [
    "systemCursorRestored": restored,
    "systemCursorBefore": ["x": before.x, "y": before.y],
    "systemCursorAfter": ["x": after.x, "y": after.y],
  ]
}

func requireDesktopControlPermission() {
  guard AXIsProcessTrusted() else {
    error("Accessibility permission is required before controlling the desktop")
  }
}

func move(_ object: [String: Any]) {
  requireDesktopControlPermission()
  json(["ok": true])
}

func click(_ object: [String: Any]) {
  requireDesktopControlPermission()
  let point = pointFromPayload(object)
  let before = currentCursor()
  postMouse(.leftMouseDown, point)
  usleep(45_000)
  postMouse(.leftMouseUp, point)
  let (restored, afterRestore) = restoreCursorIfNeeded(before)
  var response = cursorEvidence(before, restored, afterRestore)
  response.merge([
    "ok": true,
    "method": "mouse-click",
    "button": "left",
    "clickCount": 1,
  ]) { _, new in new }
  json(response)
}

func doubleClick(_ object: [String: Any]) {
  requireDesktopControlPermission()
  let point = pointFromPayload(object)
  let before = currentCursor()
  postMouse(.leftMouseDown, point, clickState: 1)
  usleep(35_000)
  postMouse(.leftMouseUp, point, clickState: 1)
  usleep(65_000)
  postMouse(.leftMouseDown, point, clickState: 2)
  usleep(35_000)
  postMouse(.leftMouseUp, point, clickState: 2)
  let (restored, afterRestore) = restoreCursorIfNeeded(before)
  var response = cursorEvidence(before, restored, afterRestore)
  response.merge([
    "ok": true,
    "method": "mouse-click",
    "button": "left",
    "clickCount": 2,
  ]) { _, new in new }
  json(response)
}

func rightClick(_ object: [String: Any]) {
  requireDesktopControlPermission()
  let point = pointFromPayload(object)
  let before = currentCursor()
  postMouse(.rightMouseDown, point, button: .right)
  usleep(45_000)
  postMouse(.rightMouseUp, point, button: .right)
  let (restored, afterRestore) = restoreCursorIfNeeded(before)
  var response = cursorEvidence(before, restored, afterRestore)
  response.merge([
    "ok": true,
    "method": "mouse-click",
    "button": "right",
    "clickCount": 1,
  ]) { _, new in new }
  json(response)
}

func scroll(_ object: [String: Any]) {
  requireDesktopControlPermission()
  let point = pointFromPayload(object)
  let deltaX = Int32(number(object["deltaX"]) ?? 0)
  let deltaY = Int32(number(object["deltaY"]) ?? 0)
  let before = currentCursor()
  guard let event = CGEvent(
    scrollWheelEvent2Source: nil,
    units: .pixel,
    wheelCount: 2,
    wheel1: deltaY,
    wheel2: deltaX,
    wheel3: 0
  ) else {
    error("Could not create scroll event")
  }
  event.location = point
  event.post(tap: .cghidEventTap)
  let (restored, afterRestore) = restoreCursorIfNeeded(before)
  var response = cursorEvidence(before, restored, afterRestore)
  response.merge([
    "ok": true,
    "method": "scroll-wheel",
    "deltaX": Double(deltaX),
    "deltaY": Double(deltaY),
  ]) { _, new in new }
  json(response)
}

func drag(_ object: [String: Any]) {
  requireDesktopControlPermission()
  let from = pointFromNestedPayload(object, "from")
  let to = pointFromNestedPayload(object, "to")
  let before = currentCursor()
  postMouse(.leftMouseDown, from)
  let steps = 8
  for index in 1...steps {
    let progress = Double(index) / Double(steps)
    let point = CGPoint(
      x: from.x + ((to.x - from.x) * progress),
      y: from.y + ((to.y - from.y) * progress)
    )
    postMouse(.leftMouseDragged, point)
    usleep(12_000)
  }
  postMouse(.leftMouseUp, to)
  let (restored, afterRestore) = restoreCursorIfNeeded(before)
  var response = cursorEvidence(before, restored, afterRestore)
  response.merge([
    "ok": true,
    "method": "mouse-drag",
    "button": "left",
  ]) { _, new in new }
  json(response)
}

func typeText(_ object: [String: Any]) {
  requireDesktopControlPermission()
  guard let text = object["text"] as? String else {
    error("Type action requires text")
  }
  let pasteboard = NSPasteboard.general
  let saved = copyPasteboardItems(pasteboard)
  if let failure = saved.error {
    error(failure)
  }
  let savedItems = saved.items
  pasteboard.clearContents()
  guard pasteboard.setString(text, forType: .string) else {
    let restored = restorePasteboard(pasteboard, savedItems)
    error("Could not write type text to the pasteboard; pasteboardRestored=\(restored)")
  }
  if let failure = postKey("v", ["cmd"]) {
    let restored = restorePasteboard(pasteboard, savedItems)
    error("Could not send paste shortcut for type action: \(failure); pasteboardRestored=\(restored)")
  }
  usleep(120_000)
  let restored = restorePasteboard(pasteboard, savedItems)
  guard restored else {
    error("Typed text was sent, but the previous pasteboard contents could not be restored")
  }
  json([
    "ok": true,
    "method": "pasteboard-cmd-v",
    "characterCount": text.count,
    "pasteboardRestored": restored,
  ])
}

func setText(_ object: [String: Any]) {
  guard AXIsProcessTrusted() else {
    error("Accessibility permission is required before setting AX text")
  }
  guard let targetIdentifier = object["targetApp"] as? String else {
    error("setText requires targetApp")
  }
  guard let query = object["query"] as? String, !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
    error("setText requires a non-empty query")
  }
  guard let text = object["text"] as? String else {
    error("setText requires text")
  }
  guard let target = targetApplication(targetIdentifier) else {
    error("Target app \(targetIdentifier) is not running")
  }
  let targetWindowId = number(object["targetWindowId"]).map(Int.init)
  guard let window = preferredWindow(
    pid: target.processIdentifier,
    explicitWindowId: targetWindowId
  )?.element else {
    error(targetWindowId == nil
      ? "Target window was not available through Accessibility"
      : "Explicit target window id \(targetWindowId!) was not available through Accessibility; no fallback window was selected")
  }
  let frontmost = resolvedFrontmostApplication()
  let targetVisibility = frontmost?.processIdentifier == target.processIdentifier ? "frontmost" : "background"
  let matched = matchingWritableElements(window: window, query: query, limit: 2)
  if matched.truncated {
    error("Writable AX text match is ambiguous because traversal was truncated")
  }
  if matched.matches.isEmpty {
    error("No unique writable AX text element matched query: \(query)")
  }
  if matched.matches.count > 1 {
    error("Multiple writable AX text elements matched query: \(query)")
  }
  let (element, candidate) = matched.matches[0]
  guard axAttributeSettable(element, kAXValueAttribute) else {
    error("Matched AX element is not writable")
  }
  let result = AXUIElementSetAttributeValue(element, kAXValueAttribute as CFString, text as CFTypeRef)
  guard result == .success else {
    error("AX set value failed: \(result.rawValue)")
  }
  json([
    "ok": true,
    "method": "accessibility-set-value",
    "targetVisibility": targetVisibility,
    "query": query,
    "matchStatus": "unique",
    "matchedElement": candidate,
    "characterCount": text.count,
  ])
}

func pressText(_ object: [String: Any]) {
  guard AXIsProcessTrusted() else {
    error("Accessibility permission is required before pressing AX elements")
  }
  guard let targetIdentifier = object["targetApp"] as? String else {
    error("pressText requires targetApp")
  }
  guard let text = object["text"] as? String, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
    error("pressText requires non-empty text")
  }
  guard let target = targetApplication(targetIdentifier) else {
    error("Target app \(targetIdentifier) is not running")
  }
  let targetWindowId = number(object["targetWindowId"]).map(Int.init)
  guard let window = preferredWindow(
    pid: target.processIdentifier,
    explicitWindowId: targetWindowId
  )?.element else {
    error(targetWindowId == nil
      ? "Target window was not available through Accessibility"
      : "Explicit target window id \(targetWindowId!) was not available through Accessibility; no fallback window was selected")
  }
  let frontmost = resolvedFrontmostApplication()
  let targetVisibility = frontmost?.processIdentifier == target.processIdentifier ? "frontmost" : "background"
  let matched = matchingPressableElements(window: window, query: text, limit: 2)
  if matched.truncated {
    error("Pressable AX text match is ambiguous because traversal was truncated")
  }
  if matched.matches.isEmpty {
    error("No unique pressable AX element matched text: \(text)")
  }
  if matched.matches.count > 1 {
    error("Multiple pressable AX elements matched text: \(text)")
  }
  let (element, candidate) = matched.matches[0]
  let result = AXUIElementPerformAction(element, kAXPressAction as CFString)
  guard result == .success else {
    error("AX press failed: \(result.rawValue)")
  }
  json([
    "ok": true,
    "method": "accessibility-press",
    "targetVisibility": targetVisibility,
    "query": text,
    "matchStatus": "unique",
    "matchedElement": candidate,
  ])
}

let keyCodes: [String: CGKeyCode] = [
  "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9,
  "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19,
  "3": 20, "4": 21, "6": 22, "5": 23, "=": 24, "9": 25, "7": 26, "-": 27, "8": 28,
  "0": 29, "]": 30, "o": 31, "u": 32, "[": 33, "i": 34, "p": 35, "return": 36,
  "l": 37, "j": 38, "'": 39, "k": 40, ";": 41, "\\": 42, ",": 43, "/": 44, "n": 45,
  "m": 46, ".": 47, "tab": 48, "space": 49, "`": 50, "delete": 51, "escape": 53,
  "left": 123, "right": 124, "down": 125, "up": 126
]

func flags(_ names: [String]) -> CGEventFlags {
  var result = CGEventFlags()
  for name in names {
    switch name.lowercased() {
    case "cmd", "command", "meta": result.insert(.maskCommand)
    case "shift": result.insert(.maskShift)
    case "alt", "option": result.insert(.maskAlternate)
    case "ctrl", "control": result.insert(.maskControl)
    default: break
    }
  }
  return result
}

func pressKey(_ object: [String: Any]) {
  requireDesktopControlPermission()
  guard let raw = object["key"] as? String else {
    error("Key action requires key")
  }
  let modifiers = object["modifiers"] as? [String] ?? []
  if let failure = postKey(raw, modifiers) {
    error(failure)
  }
  json(["ok": true, "method": "key-press", "key": raw, "modifiers": modifiers])
}

func pressHotkey(_ object: [String: Any]) {
  requireDesktopControlPermission()
  guard let raw = object["key"] as? String else {
    error("Hotkey action requires key")
  }
  let modifiers = object["modifiers"] as? [String] ?? []
  if let failure = postKey(raw, modifiers) {
    error(failure)
  }
  json(["ok": true, "method": "keyboard-shortcut", "key": raw, "modifiers": modifiers])
}

func postKey(_ raw: String, _ modifiers: [String]) -> String? {
  guard let code = keyCodes[raw.lowercased()] else {
    return "Unsupported key: \(raw)"
  }
  let eventFlags = flags(modifiers)
  guard
    let down = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true),
    let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false)
  else {
    return "Could not create keyboard event"
  }
  down.flags = eventFlags
  up.flags = eventFlags
  down.post(tap: .cghidEventTap)
  up.post(tap: .cghidEventTap)
  return nil
}

func copyPasteboardItems(_ pasteboard: NSPasteboard) -> (items: [NSPasteboardItem], error: String?) {
  guard let items = pasteboard.pasteboardItems else {
    return ([], nil)
  }
  var copies: [NSPasteboardItem] = []
  for item in items {
    if item.types.isEmpty {
      return ([], "Could not safely copy pasteboard item with no data types")
    }
    let copy = NSPasteboardItem()
    for type in item.types {
      if let data = item.data(forType: type) {
        guard copy.setData(data, forType: type) else {
          return ([], "Could not safely preserve pasteboard data for type \(type.rawValue)")
        }
        continue
      }
      if let value = item.propertyList(forType: type) {
        guard copy.setPropertyList(value, forType: type) else {
          return ([], "Could not safely preserve pasteboard property list for type \(type.rawValue)")
        }
        continue
      }
      if let string = fallbackStringForPasteboardItem(item, forType: type) {
        guard copy.setString(string, forType: type) else {
          return ([], "Could not safely preserve pasteboard string for type \(type.rawValue)")
        }
        continue
      }
      return ([], "Could not safely copy pasteboard data for type \(type.rawValue)")
    }
    copies.append(copy)
  }
  return (copies, nil)
}

func fallbackStringForPasteboardItem(_ item: NSPasteboardItem, forType targetType: NSPasteboard.PasteboardType) -> String? {
  let textTypes: [NSPasteboard.PasteboardType] = [
    .string,
    NSPasteboard.PasteboardType("public.utf8-plain-text"),
    NSPasteboard.PasteboardType("public.utf16-plain-text"),
    NSPasteboard.PasteboardType("public.utf16-external-plain-text"),
  ]
  guard textTypes.contains(targetType) else {
    return nil
  }
  for type in textTypes {
    if let string = item.string(forType: type) {
      return string
    }
    if let data = item.data(forType: type) {
      if let string = String(data: data, encoding: .utf8) {
        return string
      }
      if let string = String(data: data, encoding: .utf16) {
        return string
      }
    }
  }
  for type in item.types {
    if type == .rtf, let data = item.data(forType: type) {
      let attributed = try? NSAttributedString(
        data: data,
        options: [.documentType: NSAttributedString.DocumentType.rtf],
        documentAttributes: nil
      )
      if let string = attributed?.string {
        return string
      }
    }
  }
  return nil
}

func restorePasteboard(_ pasteboard: NSPasteboard, _ items: [NSPasteboardItem]) -> Bool {
  pasteboard.clearContents()
  if items.isEmpty {
    return true
  }
  return pasteboard.writeObjects(items)
}

func rectFromPayload(_ object: [String: Any]?) -> CGRect? {
  guard let object = object else {
    return nil
  }
  guard
    let x = number(object["x"]),
    let y = number(object["y"]),
    let width = number(object["width"]),
    let height = number(object["height"]),
    width > 0,
    height > 0
  else {
    return nil
  }
  return CGRect(x: x.rounded(), y: y.rounded(), width: width.rounded(), height: height.rounded())
}

enum NativeScreenshotError: Error {
  case unsupported(String)
}

func roundedPixelCount(_ value: CGFloat) -> Int {
  return max(1, Int(value.rounded()))
}

func screenScale(for rect: CGRect, on display: SCDisplay) -> CGFloat {
  guard display.frame.width > 0, display.frame.height > 0 else {
    return 1
  }
  let widthScale = CGFloat(display.width) / display.frame.width
  let heightScale = CGFloat(display.height) / display.frame.height
  return max(widthScale, heightScale, 1)
}

func shareableContent() throws -> SCShareableContent {
  let semaphore = DispatchSemaphore(value: 0)
  var resolvedContent: SCShareableContent?
  var resolvedError: Error?
  SCShareableContent.getExcludingDesktopWindows(false, onScreenWindowsOnly: true) {
    content,
    contentError in
    resolvedContent = content
    resolvedError = contentError
    semaphore.signal()
  }
  semaphore.wait()
  if let resolvedError = resolvedError {
    throw resolvedError
  }
  guard let resolvedContent = resolvedContent else {
    error("Screen Recording permission is required before observing the desktop")
  }
  return resolvedContent
}

func displayForRect(_ rect: CGRect?, in displays: [SCDisplay]) -> SCDisplay? {
  guard let rect = rect else {
    return displays.first
  }
  if let containing = displays.first(where: { $0.frame.intersects(rect) }) {
    return containing
  }
  return displays.first
}

func captureImage(contentFilter: SCContentFilter, configuration: SCStreamConfiguration) throws -> CGImage {
  guard #available(macOS 14.0, *) else {
    throw NativeScreenshotError.unsupported("Native screenshots require macOS 14 or newer")
  }
  let semaphore = DispatchSemaphore(value: 0)
  var resolvedImage: CGImage?
  var resolvedError: Error?
  SCScreenshotManager.captureImage(contentFilter: contentFilter, configuration: configuration) {
    image,
    captureError in
    resolvedImage = image
    resolvedError = captureError
    semaphore.signal()
  }
  semaphore.wait()
  if let resolvedError = resolvedError {
    throw resolvedError
  }
  guard let resolvedImage = resolvedImage else {
    error("Screen Recording permission is required before observing the desktop")
  }
  return resolvedImage
}

func captureDisplayImage(_ display: SCDisplay, rect: CGRect?) throws -> CGImage {
  let configuration = SCStreamConfiguration()
  if let rect = rect {
    let scale = screenScale(for: rect, on: display)
    configuration.sourceRect = rect
    configuration.width = roundedPixelCount(rect.width * scale)
    configuration.height = roundedPixelCount(rect.height * scale)
  } else {
    configuration.width = display.width
    configuration.height = display.height
  }
  return try captureImage(
    contentFilter: SCContentFilter(display: display, excludingWindows: []),
    configuration: configuration
  )
}

func captureDesktopImage(_ displays: [SCDisplay]) throws -> CGImage {
  guard !displays.isEmpty else {
    error("No display is available for screenshot")
  }
  if displays.count == 1 {
    return try captureDisplayImage(displays[0], rect: nil)
  }
  let union = displays.reduce(CGRect.null) { partial, display in
    partial.union(display.frame)
  }
  let width = roundedPixelCount(union.width)
  let height = roundedPixelCount(union.height)
  let colorSpace = CGColorSpaceCreateDeviceRGB()
  guard
    let context = CGContext(
      data: nil,
      width: width,
      height: height,
      bitsPerComponent: 8,
      bytesPerRow: 0,
      space: colorSpace,
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )
  else {
    error("Failed to create screenshot canvas")
  }
  context.clear(CGRect(x: 0, y: 0, width: width, height: height))
  for display in displays {
    let image = try captureDisplayImage(display, rect: nil)
    let destination = CGRect(
      x: display.frame.minX - union.minX,
      y: union.maxY - display.frame.maxY,
      width: display.frame.width,
      height: display.frame.height
    )
    context.draw(image, in: destination)
  }
  guard let combined = context.makeImage() else {
    error("Failed to combine display screenshots")
  }
  return combined
}

func captureImage(bounds: [String: Any]?) throws -> CGImage {
  guard #available(macOS 14.0, *) else {
    throw NativeScreenshotError.unsupported("Native screenshots require macOS 14 or newer")
  }
  let content = try shareableContent()
  if let windowIdValue = number(bounds?["windowId"]) {
    guard
      let window = content.windows.first(where: {
        $0.windowID == CGWindowID(windowIdValue)
      })
    else {
      error("Window is no longer available for screenshot")
    }
    let configuration = SCStreamConfiguration()
    configuration.width = roundedPixelCount(window.frame.width)
    configuration.height = roundedPixelCount(window.frame.height)
    configuration.scalesToFit = false
    return try captureImage(
      contentFilter: SCContentFilter(desktopIndependentWindow: window),
      configuration: configuration
    )
  }

  let rect = rectFromPayload(bounds)
  if rect == nil {
    return try captureDesktopImage(content.displays)
  }
  guard let display = displayForRect(rect, in: content.displays) else {
    error("No display is available for screenshot")
  }
  return try captureDisplayImage(display, rect: rect)
}

func captureScreenshot(_ object: [String: Any]) {
  guard let tmpDir = object["tmpDir"] as? String, !tmpDir.isEmpty else {
    error("Screenshot requires tmpDir")
  }
  let bounds = object["bounds"] as? [String: Any]
  let image: CGImage
  do {
    image = try captureImage(bounds: bounds)
  } catch NativeScreenshotError.unsupported(let message) {
    error(message)
  } catch let captureError {
    error("Screen Recording permission is required before observing the desktop: \(captureError.localizedDescription)")
  }
  let bitmap = NSBitmapImageRep(cgImage: image)
  guard let data = bitmap.representation(using: .png, properties: [:]) else {
    error("Failed to encode screenshot as PNG")
  }
  let file = URL(fileURLWithPath: tmpDir)
    .appendingPathComponent("morpheus-computer-use-\(UUID().uuidString).png")
  do {
    try data.write(to: file, options: .atomic)
  } catch let writeError {
    error("Failed to write screenshot: \(writeError.localizedDescription)")
  }
  json([
    "ok": true,
    "screenshot": [
      "path": file.path,
      "mimeType": "image/png",
      "byteSize": data.count,
    ],
  ])
}

let mcpServerInfo: [String: Any] = [
  "name": "morpheus-computer-use",
  "version": "0.1.0",
]
let mcpProtocolVersion = "2025-06-18"
let defaultMcpSessionId = "default"
let maxMcpScreenshotBytes = 12 * 1024 * 1024

final class McpComputerUseSession {
  let id: String
  var targetApp: String?
  var targetWindowId: Int?
  var includeScreenshotData: Bool
  var includePerception: Bool
  var perceptionLimit: Int
  var confirmRisk: String?
  var planOnly: Bool
  var status: String = "idle"
  var sequence: Int = 0
  var observation: [String: Any]?
  var trace: [[String: Any]] = []
  var policy: [String: Any]?
  var error: [String: Any]?
  let createdAtMs: Int64
  var updatedAtMs: Int64

  init(id: String, args: [String: Any]) {
    self.id = id
    self.targetApp = args["app"] as? String
    self.targetWindowId = number(args["windowId"]).map(Int.init)
    self.includeScreenshotData = (args["includeScreenshotData"] as? Bool) == true
    self.includePerception = (args["includePerception"] as? Bool) ?? true
    self.perceptionLimit = boundedMcpInt(args["perceptionLimit"], fallback: 40, min: 0, max: 80)
    self.confirmRisk = args["confirmRisk"] as? String
    self.planOnly = (args["planOnly"] as? Bool) == true
    self.createdAtMs = nowUnixTimestampMs()
    self.updatedAtMs = self.createdAtMs
  }

  func updateOptions(_ args: [String: Any]) {
    if let app = args["app"] as? String {
      targetApp = app
    }
    if let windowId = number(args["windowId"]) {
      targetWindowId = Int(windowId)
    }
    includeScreenshotData = (args["includeScreenshotData"] as? Bool) ?? includeScreenshotData
    includePerception = (args["includePerception"] as? Bool) ?? includePerception
    perceptionLimit = boundedMcpInt(args["perceptionLimit"], fallback: perceptionLimit, min: 0, max: 80)
    if let confirm = args["confirmRisk"] as? String {
      confirmRisk = confirm
    }
    if let planOnlyValue = args["planOnly"] as? Bool {
      planOnly = planOnlyValue
    }
  }

  func state() -> [String: Any] {
    [
      "id": id,
      "status": status,
      "createdAtMs": createdAtMs,
      "updatedAtMs": updatedAtMs,
      "target": [
        "app": targetApp as Any,
        "windowId": targetWindowId as Any,
        "window": observation?["targetApp"].flatMap { ($0 as? [String: Any])?["window"] } as Any,
      ],
      "observation": observation as Any,
      "targetVisibility": observation?["targetVisibility"] ?? "unknown",
      "frontmostApp": observation?["frontmostApp"] ?? observation?["activeApp"] ?? NSNull(),
      "targetApp": observation?["targetApp"] ?? NSNull(),
      "systemCursor": observation?["systemCursor"] ?? observation?["cursor"] ?? NSNull(),
      "agentCursor": observation?["cursor"] ?? NSNull(),
      "cursor": observation?["cursor"] ?? NSNull(),
      "pointerPath": [],
      "limitations": observation?["limitations"] ?? [],
      "overlay": [
        "mode": "target-bound",
        "visible": false,
        "reason": "Swift-native Computer Use MCP server does not require a local renderer-owned session; overlay bridge drawing remains disabled unless a foreground target-bound proof is produced.",
      ],
      "trace": trace,
      "pendingAction": NSNull(),
      "policy": policy as Any,
      "error": error as Any,
    ]
  }
}

func runMcpServer() {
  var sessions: [String: McpComputerUseSession] = [:]
  while let line = readLine(strippingNewline: true) {
    let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty {
      continue
    }
    guard
      let data = trimmed.data(using: .utf8),
      let decoded = try? JSONSerialization.jsonObject(with: data),
      let message = decoded as? [String: Any]
    else {
      writeMcpResponse(["jsonrpc": "2.0", "id": NSNull(), "error": mcpError(-32700, "Parse error")])
      continue
    }
    if message["id"] == nil {
      _ = try? handleMcpMessage(message, sessions: &sessions)
      continue
    }
    let requestId = message["id"] ?? NSNull()
    do {
      let result = try handleMcpMessage(message, sessions: &sessions)
      writeMcpResponse(["jsonrpc": "2.0", "id": requestId, "result": result ?? NSNull()])
    } catch let error as McpServerError {
      writeMcpResponse(["jsonrpc": "2.0", "id": requestId, "error": mcpError(error.code, error.message)])
    } catch {
      writeMcpResponse(["jsonrpc": "2.0", "id": requestId, "error": mcpError(-32000, "\(error)")])
    }
  }
}

struct McpServerError: Error {
  let code: Int
  let message: String
}

func handleMcpMessage(_ message: [String: Any], sessions: inout [String: McpComputerUseSession]) throws -> [String: Any]? {
  let method = message["method"] as? String
  switch method {
  case "initialize":
    return [
      "protocolVersion": mcpProtocolVersion,
      "serverInfo": mcpServerInfo,
      "capabilities": ["tools": [:]],
    ]
  case "tools/list":
    return ["tools": mcpToolDefinitions()]
  case "tools/call":
    let params = (message["params"] as? [String: Any]) ?? [:]
    guard let name = params["name"] as? String else {
      throw McpServerError(code: -32602, message: "Tool name is required")
    }
    let args = (params["arguments"] as? [String: Any]) ?? [:]
    return try callMcpTool(name, args, sessions: &sessions)
  case "notifications/initialized":
    return nil
  default:
    throw McpServerError(code: -32601, message: "Unsupported method: \(method ?? "unknown")")
  }
}

func callMcpTool(_ name: String, _ args: [String: Any], sessions: inout [String: McpComputerUseSession]) throws -> [String: Any] {
  switch name {
  case "computer.permissions_status":
    return formatMcpToolResult(
      mcpPermissionsStatus(args),
      includeImageContent: args["includeScreenshotData"] as? Bool == true,
      includeDiagnostics: args["includeDiagnostics"] as? Bool == true
    )
  case "computer.start_session":
    let id = mcpSessionId(args)
    let session = McpComputerUseSession(id: id, args: args)
    sessions[id] = session
    observeMcpSession(session, reason: "start")
    return formatMcpToolResult([
      "ok": true,
      "tool": name,
      "sessionId": id,
      "status": "completed",
      "permissions": mcpPermissions(from: session.observation),
      "state": session.state(),
    ],
    includeImageContent: session.includeScreenshotData,
    includeDiagnostics: args["includeDiagnostics"] as? Bool == true)
  case "computer.observe":
    let session = mcpGetOrCreateSession(args, sessions: &sessions)
    observeMcpSession(session, reason: "mcp")
    return formatMcpToolResult([
      "ok": true,
      "tool": name,
      "sessionId": session.id,
      "status": "completed",
      "permissions": mcpPermissions(from: session.observation),
      "state": session.state(),
    ],
    includeImageContent: session.includeScreenshotData,
    includeDiagnostics: args["includeDiagnostics"] as? Bool == true)
  case "computer.find_text":
    let query = try mcpRequiredString(args["text"], "text")
    let session = mcpGetOrCreateSession(args, sessions: &sessions)
    observeMcpSession(session, reason: "pre-action")
    let action: [String: Any] = [
      "type": "findText",
      "text": query,
      "maxMatches": boundedMcpInt(args["maxMatches"], fallback: 20, min: 1, max: 20),
    ]
    let policy = mcpPolicyForAction(action, session: session)
    session.policy = policy
    if policy["allowed"] as? Bool != true {
      appendMcpTrace(session, action: action, policy: policy, evidence: NSNull(), status: "blocked", error: policy["reason"] as? String)
      return formatMcpToolResult([
        "ok": true,
        "tool": name,
        "sessionId": session.id,
        "action": action,
        "status": "blocked",
        "policy": policy,
        "evidence": NSNull(),
        "audit": mcpAudit(session: session, status: "blocked", evidence: NSNull()),
        "error": policy["reason"] as Any,
        "permissions": mcpPermissions(from: session.observation),
        "state": session.state(),
      ],
      includeImageContent: session.includeScreenshotData,
      includeDiagnostics: args["includeDiagnostics"] as? Bool == true)
    }
    let evidence = mcpFindText(query: query, maxMatches: boundedMcpInt(args["maxMatches"], fallback: 20, min: 1, max: 20), session: session)
    appendMcpTrace(session, action: action, policy: policy, evidence: evidence, status: "completed", error: nil)
    return formatMcpToolResult([
      "ok": true,
      "tool": name,
      "sessionId": session.id,
      "action": action,
      "status": "completed",
      "policy": session.policy as Any,
      "evidence": evidence,
      "audit": mcpAudit(session: session, status: "completed", evidence: evidence),
      "error": NSNull(),
      "permissions": mcpPermissions(from: session.observation),
      "state": session.state(),
    ],
    includeImageContent: session.includeScreenshotData,
    includeDiagnostics: args["includeDiagnostics"] as? Bool == true)
  case "computer.act":
    guard let action = args["action"] as? [String: Any] else {
      throw McpServerError(code: -32602, message: "action must be an object")
    }
    let session = mcpGetOrCreateSession(args, sessions: &sessions)
    let result = try mcpRunAction(action, session: session)
    return formatMcpToolResult(
      result,
      includeImageContent: session.includeScreenshotData,
      includeDiagnostics: args["includeDiagnostics"] as? Bool == true
    )
  case "computer.stop":
    let id = mcpSessionId(args)
    let session = sessions.removeValue(forKey: id)
    session?.status = "stopped"
    session?.updatedAtMs = nowUnixTimestampMs()
    return formatMcpToolResult([
      "ok": true,
      "tool": name,
      "sessionId": id,
      "status": session == nil ? "skipped" : "completed",
      "permissions": mcpPermissions(from: session?.observation),
      "state": session?.state() as Any,
    ],
    includeImageContent: args["includeScreenshotData"] as? Bool == true,
    includeDiagnostics: args["includeDiagnostics"] as? Bool == true)
  default:
    throw McpServerError(code: -32601, message: "Unsupported Computer Use MCP tool: \(name)")
  }
}

func mcpGetOrCreateSession(_ args: [String: Any], sessions: inout [String: McpComputerUseSession]) -> McpComputerUseSession {
  let id = mcpSessionId(args)
  if let session = sessions[id] {
    session.updateOptions(args)
    return session
  }
  let session = McpComputerUseSession(id: id, args: args)
  sessions[id] = session
  observeMcpSession(session, reason: "start")
  return session
}

func observeMcpSession(_ session: McpComputerUseSession, reason: String) {
  var request: [String: Any] = [
    "includePerception": session.includePerception,
    "perceptionLimit": session.perceptionLimit,
  ]
  if let targetApp = session.targetApp {
    request["targetApp"] = targetApp
  }
  if let targetWindowId = session.targetWindowId {
    request["targetWindowId"] = targetWindowId
  }
  var result = runNativeHelperCommand("observe", request)
  mcpAttachScreenshots(to: &result, includeScreenshotData: session.includeScreenshotData)
  session.sequence += 1
  session.observation = result
  session.observation?["sequence"] = session.sequence
  session.observation?["reason"] = reason
  session.observation?["observedAtMs"] = nowUnixTimestampMs()
  session.status = (result["ok"] as? Bool) == false ? "error" : "active"
  session.error = (result["ok"] as? Bool) == false ? ["phase": "observe", "message": result["error"] ?? "observe failed", "atMs": nowUnixTimestampMs()] : nil
  if session.targetApp == nil,
    let app = result["frontmostApp"] as? [String: Any] ?? result["activeApp"] as? [String: Any] {
    session.targetApp = app["bundleIdentifier"] as? String ?? app["name"] as? String
  }
  session.updatedAtMs = nowUnixTimestampMs()
}

func mcpRunAction(_ action: [String: Any], session: McpComputerUseSession) throws -> [String: Any] {
  observeMcpSession(session, reason: "pre-action")
  let beforeObservation = session.observation
  let normalized = try normalizeMcpAction(action)
  var activationEvidence: [String: Any]? = nil
  if mcpShouldActivateTarget(normalized, session: session),
    let targetApp = session.targetApp {
    let activationResult = runNativeHelperCommand("activate", [
      "targetApp": targetApp,
    ])
    observeMcpSession(session, reason: "post-activation")
    activationEvidence = [
      "attempted": true,
      "targetApp": targetApp,
      "result": activationResult,
      "before": [
        "observationSequence": beforeObservation?["sequence"] ?? NSNull(),
        "targetVisibility": beforeObservation?["targetVisibility"] ?? "unknown",
        "frontmostApp": beforeObservation?["frontmostApp"] ?? NSNull(),
      ],
      "reobserved": [
        "observationSequence": session.observation?["sequence"] ?? NSNull(),
        "targetVisibility": session.observation?["targetVisibility"] ?? "unknown",
        "frontmostApp": session.observation?["frontmostApp"] ?? NSNull(),
        "targetApp": session.observation?["targetApp"] ?? NSNull(),
        "recipientProof": session.observation?["recipientProof"] ?? NSNull(),
        "interference": session.observation?["interference"] ?? NSNull(),
      ],
    ]
  }
  let dispatchObservation = session.observation
  let policy = mcpPolicyForAction(normalized, session: session)
  session.policy = policy
  if policy["allowed"] as? Bool != true {
    let blockedEvidence: Any = activationEvidence == nil
      ? NSNull()
      : ["activation": activationEvidence as Any]
    appendMcpTrace(
      session,
      action: traceMcpAction(normalized),
      policy: policy,
      evidence: blockedEvidence,
      status: "blocked",
      error: policy["reason"] as? String,
      beforeObservation: beforeObservation,
      dispatchObservation: dispatchObservation
    )
    return [
      "ok": true,
      "tool": "computer.act",
      "sessionId": session.id,
      "action": traceMcpAction(normalized),
      "status": "blocked",
      "policy": policy,
      "evidence": blockedEvidence,
      "activation": activationEvidence as Any,
      "audit": mcpAudit(
        session: session,
        status: "blocked",
        evidence: blockedEvidence,
        beforeObservation: beforeObservation,
        dispatchObservation: dispatchObservation
      ),
      "error": policy["reason"] as Any,
      "permissions": mcpPermissions(from: session.observation),
      "state": session.state(),
    ]
  }
  let rawEvidence: Any
  let status: String
  let errorMessage: String?
  do {
    rawEvidence = try executeMcpAction(normalized, session: session)
    status = ((rawEvidence as? [String: Any])?["ok"] as? Bool) == false ? "failed" : "completed"
    errorMessage = (rawEvidence as? [String: Any])?["error"] as? String
  } catch {
    rawEvidence = ["ok": false, "error": "\(error)"]
    status = "failed"
    errorMessage = "\(error)"
  }
  observeMcpSession(session, reason: "post-action")
  let evidence = mcpActionEvidence(
    mcpEvidenceWithActivation(rawEvidence, activationEvidence: activationEvidence),
    action: normalized,
    targetApp: session.targetApp,
    before: dispatchObservation,
    after: session.observation
  )
  appendMcpTrace(
    session,
    action: traceMcpAction(normalized),
    policy: policy,
    evidence: evidence,
    status: status,
    error: errorMessage,
    beforeObservation: beforeObservation,
    dispatchObservation: dispatchObservation
  )
  return [
    "ok": true,
    "tool": "computer.act",
    "sessionId": session.id,
    "action": traceMcpAction(normalized),
    "status": status,
    "policy": policy,
    "evidence": evidence,
    "audit": mcpAudit(
      session: session,
      status: status,
      evidence: evidence,
      beforeObservation: beforeObservation,
      dispatchObservation: dispatchObservation
    ),
    "error": errorMessage as Any,
    "permissions": mcpPermissions(from: session.observation),
    "state": session.state(),
  ]
}

func mcpEvidenceWithActivation(
  _ rawEvidence: Any,
  activationEvidence: [String: Any]?
) -> Any {
  guard let activationEvidence = activationEvidence else {
    return rawEvidence
  }
  var evidence = rawEvidence as? [String: Any] ?? ["result": rawEvidence]
  evidence["activation"] = activationEvidence
  return evidence
}

func mcpRequiresForegroundTarget(_ action: [String: Any]) -> Bool {
  let type = action["type"] as? String ?? ""
  return [
    "click",
    "clickText",
    "doubleClick",
    "rightClick",
    "scroll",
    "drag",
    "type",
    "key",
    "hotkey",
  ].contains(type)
}

func mcpShouldActivateTarget(
  _ action: [String: Any],
  session: McpComputerUseSession
) -> Bool {
  mcpPolicyBeforeActivation(action, session: session) == nil &&
    mcpRequiresForegroundTarget(action) &&
    session.targetApp != nil &&
    session.observation?["targetVisibility"] as? String != "frontmost"
}

func mcpActionEvidence(
  _ rawEvidence: Any,
  action: [String: Any],
  targetApp: String?,
  before: [String: Any]?,
  after: [String: Any]?
) -> Any {
  guard var evidence = rawEvidence as? [String: Any] else {
    return rawEvidence
  }
  let type = action["type"] as? String ?? ""
  guard ["type", "key", "hotkey"].contains(type) else {
    return evidence
  }
  let recipientProof = before?["recipientProof"] as? [String: Any]
  let recipientMatchesTarget = canonicalAppMatchesTarget(
    recipientProof?["application"],
    target: targetApp
  )
  evidence["inputRecipient"] = [
    "kind": "keyboard-recipient",
    "observationSequence": before?["sequence"] ?? NSNull(),
    "proof": recipientProof as Any,
    "targetApp": targetApp as Any,
    "matchesTarget": recipientMatchesTarget,
    "interference": before?["interference"] ?? NSNull(),
    "after": [
      "observationSequence": after?["sequence"] ?? NSNull(),
      "proof": after?["recipientProof"] ?? NSNull(),
    ],
  ]
  return evidence
}

func executeMcpAction(_ action: [String: Any], session: McpComputerUseSession) throws -> Any {
  let type = action["type"] as? String ?? ""
  switch type {
  case "move":
    return ["ok": true, "method": "agent-cursor", "point": ["x": action["x"] ?? 0, "y": action["y"] ?? 0]]
  case "wait":
    let waitMs = boundedMcpInt(action["ms"], fallback: 1_000, min: 0, max: 10_000)
    usleep(useconds_t(waitMs * 1_000))
    return ["ok": true, "method": "timer", "waitMs": waitMs]
  case "findText":
    return mcpFindText(query: try mcpRequiredString(action["text"], "text"), maxMatches: boundedMcpInt(action["maxMatches"], fallback: 20, min: 1, max: 20), session: session)
  case "clickText":
    let match = mcpFindText(query: try mcpRequiredString(action["text"], "text"), maxMatches: 2, session: session)
    guard match["matchStatus"] as? String == "unique",
      let point = match["point"] as? [String: Any] else {
      return match
    }
    var nativeAction = point
    nativeAction["type"] = "click"
    let native = runNativeHelperCommand("click", nativeAction)
    return mergeDictionaries(match, ["compiledAction": nativeAction, "nativeResult": native])
  case "setText":
    guard let targetApp = session.targetApp else {
      return ["ok": false, "reason": "setText requires a target app"]
    }
    var nativeAction: [String: Any] = [
      "targetApp": targetApp,
      "query": try mcpRequiredString(action["query"], "query"),
      "text": action["text"] as? String ?? "",
    ]
    if let targetWindowId = session.targetWindowId {
      nativeAction["targetWindowId"] = targetWindowId
    }
    return runNativeHelperCommand("setText", nativeAction)
  case "pressText":
    guard let targetApp = session.targetApp else {
      return ["ok": false, "reason": "pressText requires a target app"]
    }
    var nativeAction: [String: Any] = [
      "targetApp": targetApp,
      "text": try mcpRequiredString(action["text"], "text"),
    ]
    if let targetWindowId = session.targetWindowId {
      nativeAction["targetWindowId"] = targetWindowId
    }
    return runNativeHelperCommand("pressText", nativeAction)
  case "click", "doubleClick", "rightClick", "scroll", "drag", "type", "key", "hotkey":
    return runNativeHelperCommand(type, action)
  default:
    throw McpServerError(code: -32602, message: "Unsupported Computer Use action: \(type)")
  }
}

func runNativeHelperCommand(_ command: String, _ payload: [String: Any]) -> [String: Any] {
  guard let data = try? JSONSerialization.data(withJSONObject: payload, options: []) else {
    return ["ok": false, "error": "Could not serialize native command payload"]
  }
  let process = Process()
  process.executableURL = executableURL()
  process.arguments = [command, data.base64EncodedString()]
  let output = Pipe()
  let errorOutput = Pipe()
  process.standardOutput = output
  process.standardError = errorOutput
  do {
    try process.run()
    process.waitUntilExit()
  } catch {
    return ["ok": false, "error": "Could not run native command: \(error.localizedDescription)"]
  }
  let stdout = output.fileHandleForReading.readDataToEndOfFile()
  let stderr = errorOutput.fileHandleForReading.readDataToEndOfFile()
  guard
    let decoded = try? JSONSerialization.jsonObject(with: stdout),
    let object = decoded as? [String: Any]
  else {
    return [
      "ok": false,
      "error": String(data: stderr, encoding: .utf8) ?? "Native command did not return JSON",
      "exitCode": Int(process.terminationStatus),
    ]
  }
  return object
}

func mcpPermissionsStatus(_ args: [String: Any]) -> [String: Any] {
  let diagnostics = mcpPermissionDiagnostics()
  if args["includeObservation"] as? Bool == false {
    return [
      "ok": true,
      "tool": "computer.permissions_status",
      "status": "completed",
      "permissions": ["screenRecording": "unknown", "accessibilityTrusted": "unknown"],
      "diagnostics": diagnostics,
      "limitations": mcpPermissionLimitations(diagnostics),
    ]
  }
  let session = McpComputerUseSession(id: defaultMcpSessionId, args: args)
  observeMcpSession(session, reason: "permissions-status")
  return [
    "ok": session.error == nil,
    "tool": "computer.permissions_status",
    "sessionId": session.id,
    "status": session.error == nil ? "completed" : "failed",
    "permissions": mcpPermissions(from: session.observation),
    "diagnostics": diagnostics,
    "limitations": mcpPermissionLimitations(diagnostics),
    "state": session.error == nil ? session.state() : NSNull(),
    "error": session.error?["message"] as Any,
  ]
}

func mcpPermissionDiagnostics() -> [String: Any] {
  let paths = helperBundlePaths()
  let stablePath = ProcessInfo.processInfo.environment["MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH"] ?? "/Applications/Root Worker Computer Use.app"
  let usesStable = URL(fileURLWithPath: stablePath).standardizedFileURL.path == paths.bundle.standardizedFileURL.path
  return [
    "contract": "helper-as-mcp-server",
    "helperMode": "swift-native-mcp-server",
    "mcpServer": [
      "entrypoint": paths.executable.path,
      "pid": Int(getpid()),
      "ppid": Int(getppid()),
      "platform": "darwin",
      "overlaySocketPath": ProcessInfo.processInfo.environment["MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH"] as Any,
    ],
    "permissionSubject": [
      "bundleIdentifier": Bundle.main.bundleIdentifier ?? "com.openai.root-worker-prototype.computer-use.dev",
      "bundlePath": paths.bundle.path,
      "executablePath": paths.executable.path,
      "helperExecutablePath": paths.executable.path,
      "nativeHelperExecutablePath": paths.executable.path,
      "serviceSocketPath": NSNull(),
      "stableHelperAppPath": stablePath,
      "effectiveHelperAppPath": paths.bundle.path,
      "usesStableHelperApp": usesStable,
      "packagedHelperBundle": true,
      "packagedNativeHelperExecutable": true,
      "nativeHelperIsBundleExecutable": true,
      "nativeInvocationMode": "swift-native-mcp-server",
      "stablePermissionSubject": usesStable,
      "nativeControlSubject": usesStable ? "stable-swift-native-mcp-server" : "release-local-swift-native-mcp-server",
      "ownedCapabilities": ["accessibility", "screen-recording", "native-input"],
      "note": usesStable
        ? "Authorize the stable Computer Use helper shown by macOS for Screen Recording and Accessibility. The helper app directly owns the MCP server and native Computer Use runtime."
        : "This Computer Use helper is release-local instead of the configured stable helper path; macOS may require authorization again after Runtime Capsule releases.",
    ],
    "runtimeSubject": [
      "ownsAccessibility": false,
      "ownsScreenRecording": false,
      "ownsNativeInput": false,
      "note": "The Electron Runtime configures and supervises the MCP server but does not execute helper-owned Accessibility, ScreenCaptureKit, or CGEvent operations.",
    ],
  ]
}

func mcpPermissionLimitations(_ diagnostics: [String: Any]) -> [[String: String]] {
  var limitations = [[
    "code": "launcher-not-permission-subject",
    "message": "The outer Launcher supervises Runtime Capsule selection and is not the Computer Use permission subject.",
  ]]
  let subject = diagnostics["permissionSubject"] as? [String: Any]
  if subject?["stablePermissionSubject"] as? Bool != true {
    limitations.append([
      "code": "helper-not-stable-permission-subject",
      "message": "The helper is running outside the configured stable Computer Use helper path; macOS may require authorization for this release-local helper.",
    ])
  }
  return limitations
}

func mcpPermissions(from observation: [String: Any]?) -> [String: Any] {
  [
    "screenRecording": observation?["screenshot"] == nil ? "unknown" : "granted",
    "accessibilityTrusted": observation?["accessibilityTrusted"] as Any? ?? "unknown",
    "targetVisibility": observation?["targetVisibility"] ?? "unknown",
  ]
}

func mcpAttachScreenshots(to observation: inout [String: Any], includeScreenshotData: Bool) {
  let fullScreenshot = mcpCaptureScreenshot(bounds: nil, includeScreenshotData: includeScreenshotData)
  if let screenshot = fullScreenshot["screenshot"] as? [String: Any] {
    observation["screenshot"] = screenshot
  } else if fullScreenshot["ok"] as? Bool == false {
    observation["screenshotError"] = fullScreenshot["error"] ?? "Screen Recording permission is required before observing the desktop"
  }

  guard
    (observation["ok"] as? Bool) != false,
    let cropBounds = mcpCropBounds(from: observation)
  else {
    return
  }
  let cropResult = mcpCaptureScreenshot(bounds: cropBounds, includeScreenshotData: includeScreenshotData)
  guard let cropScreenshot = cropResult["screenshot"] as? [String: Any] else {
    if observation["targetVisibility"] as? String == "background" {
      mcpAppendPerceptionLimitation(to: &observation, [
        "code": "background-window-capture-unavailable",
        "message": "Background target window bounds were available, but a native window screenshot was not available.",
      ])
    }
    return
  }
  var perception = observation["perception"] as? [String: Any] ?? [:]
  var windowCrop = perception["windowCrop"] as? [String: Any] ?? [
    "source": "target-window",
    "coordinateSpace": "screen",
    "bounds": cropBounds,
  ]
  windowCrop["screenshot"] = cropScreenshot
  perception["windowCrop"] = windowCrop
  observation["perception"] = perception
}

func mcpCaptureScreenshot(bounds: [String: Any]?, includeScreenshotData: Bool) -> [String: Any] {
  var request: [String: Any] = ["tmpDir": NSTemporaryDirectory()]
  if let bounds = bounds {
    request["bounds"] = bounds
  }
  let result = runNativeHelperCommand("screenshot", request)
  guard
    (result["ok"] as? Bool) == true,
    let screenshot = result["screenshot"] as? [String: Any],
    let path = screenshot["path"] as? String
  else {
    return result
  }
  defer {
    try? FileManager.default.removeItem(atPath: path)
  }
  guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)) else {
    return [
      "ok": false,
      "error": "Could not read native screenshot file",
    ]
  }
  let output = mcpScreenshotOutput(
    data: data,
    mimeType: screenshot["mimeType"] as? String ?? "image/png",
    includeScreenshotData: includeScreenshotData
  )
  return [
    "ok": true,
    "screenshot": output,
  ]
}

func mcpScreenshotOutput(
  data: Data,
  mimeType: String,
  includeScreenshotData: Bool
) -> [String: Any] {
  var output: [String: Any] = [
    "mimeType": mimeType,
    "byteSize": data.count,
    "pathOmitted": "Temporary screenshot file remains helper-owned and is omitted from MCP output.",
  ]
  if includeScreenshotData && data.count <= maxMcpScreenshotBytes {
    output["dataUrl"] = "data:\(mimeType);base64,\(data.base64EncodedString())"
  } else {
    output["dataUrlOmitted"] = true
  }
  if includeScreenshotData && data.count > maxMcpScreenshotBytes {
    output["imageContentOmitted"] = [
      "code": "screenshot-too-large",
      "message": "Screenshot exceeded the 12 MiB MCP image limit and was omitted before base64 encoding.",
      "maximumBytes": maxMcpScreenshotBytes,
      "actualBytes": data.count,
    ]
  }
  return output
}

func mcpCropBounds(from observation: [String: Any]) -> [String: Any]? {
  if let explicitWindowId = number(observation["targetWindowId"]).map(Int.init) {
    guard
      let targetApp = observation["targetApp"] as? [String: Any],
      let window = targetApp["window"] as? [String: Any],
      number(window["windowId"]).map(Int.init) == explicitWindowId
    else {
      return nil
    }
  }
  if observation["targetVisibility"] as? String == "background",
    let targetApp = observation["targetApp"] as? [String: Any],
    let window = targetApp["window"] as? [String: Any],
    let windowId = number(window["windowId"]) {
    return ["windowId": Int(windowId)]
  }
  if let perception = observation["perception"] as? [String: Any],
    let windowCrop = perception["windowCrop"] as? [String: Any],
    let bounds = windowCrop["bounds"] as? [String: Any] {
    return bounds
  }
  if let targetApp = observation["targetApp"] as? [String: Any],
    let bounds = mcpWindowBounds(targetApp["window"] as? [String: Any]) {
    return bounds
  }
  if let frontmostApp = observation["frontmostApp"] as? [String: Any],
    let bounds = mcpWindowBounds(frontmostApp["window"] as? [String: Any]) {
    return bounds
  }
  return nil
}

func mcpWindowBounds(_ window: [String: Any]?) -> [String: Any]? {
  guard
    let position = window?["position"] as? [String: Any],
    let size = window?["size"] as? [String: Any],
    let x = number(position["x"]),
    let y = number(position["y"]),
    let width = number(size["width"]),
    let height = number(size["height"])
  else {
    return nil
  }
  return ["x": x, "y": y, "width": width, "height": height]
}

func mcpAppendPerceptionLimitation(to observation: inout [String: Any], _ limitation: [String: String]) {
  var perception = observation["perception"] as? [String: Any] ?? [:]
  var limitations = perception["limitations"] as? [[String: String]] ?? []
  if !limitations.contains(where: { $0["code"] == limitation["code"] }) {
    limitations.append(limitation)
  }
  perception["limitations"] = limitations
  observation["perception"] = perception
}

func mcpFindText(query: String, maxMatches: Int, session: McpComputerUseSession) -> [String: Any] {
  if session.observation == nil {
    observeMcpSession(session, reason: "find-text")
  }
  let normalized = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  let elements = (((session.observation?["perception"] as? [String: Any])?["accessibilityElements"] as? [[String: Any]]) ?? [])
  let matches = elements.filter { element in
    let text = [
      element["title"] as? String,
      element["value"] as? String,
      element["description"] as? String,
    ].compactMap { $0 }.joined(separator: " ").lowercased()
    return !normalized.isEmpty && text.contains(normalized)
  }.prefix(maxMatches).map { element -> [String: Any] in
    var copy = element
    if copy["point"] == nil {
      copy["point"] = copy["center"]
    }
    return copy
  }
  let status = matches.count == 1 ? "unique" : matches.isEmpty ? "none" : "multiple"
  return [
    "ok": true,
    "method": "accessibility-text-match",
    "query": query,
    "matchStatus": status,
    "matches": Array(matches),
    "candidates": Array(matches),
    "point": matches.first?["point"] ?? NSNull(),
    "reason": matches.isEmpty ? "No visible text matched query: \(query)" : NSNull(),
  ]
}

func normalizeMcpAction(_ action: [String: Any]) throws -> [String: Any] {
  guard let type = action["type"] as? String else {
    throw McpServerError(code: -32602, message: "Computer Use action requires type")
  }
  var normalized = action
  normalized["type"] = type
  switch type {
  case "move", "click", "doubleClick", "rightClick", "scroll":
    try pointFromMcpAction(action)
  case "drag":
    guard action["from"] is [String: Any], action["to"] is [String: Any] else {
      throw McpServerError(code: -32602, message: "drag action requires from and to points")
    }
  case "findText", "clickText":
    normalized["text"] = try mcpRequiredString(action["text"], "text")
  case "pressText":
    normalized["text"] = try mcpRequiredString(action["text"] ?? action["query"] ?? action["target"], "text")
  case "setText":
    normalized["query"] = try mcpRequiredString(action["query"] ?? action["target"] ?? action["textQuery"], "query")
    normalized["text"] = action["text"] as? String ?? ""
  case "type":
    normalized["text"] = action["text"] as? String ?? ""
  case "key", "hotkey":
    normalized["key"] = try mcpRequiredString(action["key"], "key")
  case "wait":
    normalized["ms"] = boundedMcpInt(action["ms"], fallback: 1_000, min: 0, max: 10_000)
  default:
    throw McpServerError(code: -32602, message: "Unsupported Computer Use action: \(type)")
  }
  return normalized
}

func pointFromMcpAction(_ action: [String: Any]) throws {
  guard number(action["x"]) != nil, number(action["y"]) != nil else {
    throw McpServerError(code: -32602, message: "\(action["type"] ?? "point") action requires x and y")
  }
}

func mcpPolicyForAction(_ action: [String: Any], session: McpComputerUseSession) -> [String: Any] {
  if let policy = mcpPolicyBeforeActivation(action, session: session) {
    return policy
  }
  let type = action["type"] as? String ?? ""
  let risk = mcpRiskLevel(action)
  if mcpRequiresForegroundTarget(action),
    session.targetApp != nil,
    session.observation?["targetVisibility"] as? String != "frontmost" {
    return mcpPolicy(
      kind: "target-mismatch",
      risk: risk,
      allowed: false,
      reason: "Target app is not the Accessibility focused frontmost input recipient after activation; refusing to send global native input.",
      session: session
    )
  }
  if ["type", "key", "hotkey"].contains(type) {
    let recipientProof = session.observation?["recipientProof"] as? [String: Any]
    let recipientWindow = recipientProof?["window"] as? [String: Any]
    let recipientWindowId = number(recipientWindow?["id"]).map(Int.init)
    let recipientMatchesTarget = canonicalAppMatchesTarget(
      recipientProof?["application"],
      target: session.targetApp
    )
    let explicitWindowMatches = session.targetWindowId == nil ||
      recipientWindowId == session.targetWindowId
    if session.observation?["targetVisibility"] as? String != "frontmost" ||
      recipientProof?["verified"] as? Bool != true ||
      !recipientMatchesTarget ||
      !explicitWindowMatches {
      return mcpPolicy(
        kind: "input-recipient-window-mismatch",
        risk: risk,
        allowed: false,
        reason: "The target application and window were not verified as the current keyboard recipient; refusing to send global keyboard input.",
        session: session
      )
    }
  }
  return mcpPolicy(kind: risk == "low" ? "low-risk" : "side-effect", risk: risk, allowed: true, reason: risk == "low" ? nil : "Computer Use side-effect action.", session: session)
}

func mcpPolicyBeforeActivation(
  _ action: [String: Any],
  session: McpComputerUseSession
) -> [String: Any]? {
  let type = action["type"] as? String ?? ""
  let risk = mcpRiskLevel(action)
  if session.planOnly && (risk == "medium" || risk == "high") {
    return mcpPolicy(kind: "plan-only", risk: risk, allowed: false, reason: "Computer Use plan-only mode blocked this real desktop side-effect before native input.", session: session)
  }
  if risk == "high" && session.confirmRisk != "high" && session.confirmRisk != "all" {
    return mcpPolicy(kind: "requires-confirmation", risk: risk, allowed: false, reason: "High-risk Computer Use action requires --confirm-risk high before native input is sent.", session: session)
  }
  if type != "wait" && type != "move" {
    guard session.error == nil,
      session.observation?["ok"] as? Bool == true else {
      return mcpPolicy(
        kind: "observation-unavailable",
        risk: risk,
        allowed: false,
        reason: "A successful native observation is required before controlling the desktop.",
        session: session
      )
    }
    guard session.observation?["accessibilityTrusted"] as? Bool == true else {
      return mcpPolicy(
        kind: "needs-permission",
        risk: risk,
        allowed: false,
        reason: "Verified Accessibility permission is required before controlling the desktop.",
        session: session
      )
    }
  }
  let isWindowBound = type != "wait" && type != "move"
  if isWindowBound, let explicitWindowId = session.targetWindowId {
    let targetApp = session.observation?["targetApp"] as? [String: Any]
    let window = targetApp?["window"] as? [String: Any]
    let observedWindowId = number(window?["windowId"]).map(Int.init)
    if observedWindowId != explicitWindowId {
      return mcpPolicy(
        kind: "target-window-mismatch",
        risk: risk,
        allowed: false,
        reason: "Explicit target window id \(explicitWindowId) is unavailable; refusing to use a ranked fallback window.",
        session: session
      )
    }
  }
  return nil
}

func mcpPolicy(kind: String, risk: String, allowed: Bool, reason: String?, session: McpComputerUseSession) -> [String: Any] {
  [
    "kind": kind,
    "allowed": allowed,
    "reason": reason as Any,
    "riskLevel": risk,
    "riskCategories": risk == "low" ? ["agent-evidence"] : ["native-side-effect"],
    "requiresConfirmation": risk == "high",
    "confirmationSatisfied": risk == "high" && (session.confirmRisk == "high" || session.confirmRisk == "all"),
    "operationBoundary": "computer-use-mcp-session",
  ]
}

func mcpRiskLevel(_ action: [String: Any]) -> String {
  let type = action["type"] as? String ?? ""
  if type == "findText" || type == "move" || type == "wait" {
    return "low"
  }
  let text = "\(action["text"] ?? "") \(action["query"] ?? "")".lowercased()
  for risky in ["password", "passcode", "token", "secret", "delete", "remove", "send", "submit", "purchase", "buy", "transfer", "bank", "credit", "sudo", "rm -rf"] {
    if text.contains(risky) {
      return "high"
    }
  }
  if (type == "key" || type == "hotkey"),
    let key = (action["key"] as? String)?.lowercased(),
    let modifiers = action["modifiers"] as? [String],
    modifiers.map({ $0.lowercased() }).contains(where: { ["cmd", "command", "meta"].contains($0) }),
    ["delete", "q", "w"].contains(key) {
    return "high"
  }
  return ["click", "clickText", "pressText", "doubleClick", "rightClick", "scroll", "type", "key", "hotkey", "drag", "setText"].contains(type) ? "medium" : "low"
}

func appendMcpTrace(
  _ session: McpComputerUseSession,
  action: Any,
  policy: [String: Any],
  evidence: Any,
  status: String,
  error: String?,
  beforeObservation: [String: Any]? = nil,
  dispatchObservation: [String: Any]? = nil
) {
  session.sequence += 1
  let before = beforeObservation ?? session.observation
  let dispatch = dispatchObservation ?? before
  let item: [String: Any] = [
    "id": UUID().uuidString,
    "sequence": session.sequence,
    "action": action,
    "policy": policy,
    "status": status,
    "error": error as Any,
    "startedAtMs": nowUnixTimestampMs(),
    "completedAtMs": nowUnixTimestampMs(),
    "observationSequence": before?["sequence"] ?? NSNull(),
    "postObservationSequence": session.observation?["sequence"] ?? NSNull(),
    "evidence": evidence,
    "audit": mcpAudit(
      session: session,
      status: status,
      evidence: evidence,
      beforeObservation: before,
      dispatchObservation: dispatch
    ),
  ]
  session.trace.append(item)
  if session.trace.count > 80 {
    session.trace.removeFirst(session.trace.count - 80)
  }
  session.policy = policy
  session.status = status == "blocked" ? "active" : status == "failed" ? "error" : "active"
  session.error = error == nil ? nil : ["phase": "action", "message": error!, "atMs": nowUnixTimestampMs()]
  session.updatedAtMs = nowUnixTimestampMs()
}

func mcpAudit(
  session: McpComputerUseSession,
  status: String,
  evidence: Any,
  beforeObservation: [String: Any]? = nil,
  dispatchObservation: [String: Any]? = nil
) -> [String: Any] {
  let before = beforeObservation ?? session.observation
  let dispatch = dispatchObservation ?? before
  return [
    "version": "computer-use-audit-v1",
    "phase": status,
    "operationBoundary": "computer-use-mcp-session",
    "planOnly": session.planOnly,
    "before": [
      "observationSequence": before?["sequence"] ?? NSNull(),
      "targetVisibility": before?["targetVisibility"] ?? "unknown",
      "accessibilityTrusted": before?["accessibilityTrusted"] as Any? ?? NSNull(),
      "frontmostApp": before?["frontmostApp"] ?? NSNull(),
      "interference": before?["interference"] ?? NSNull(),
    ],
    "dispatch": [
      "observationSequence": dispatch?["sequence"] ?? NSNull(),
      "targetVisibility": dispatch?["targetVisibility"] ?? "unknown",
      "accessibilityTrusted": dispatch?["accessibilityTrusted"] as Any? ?? NSNull(),
      "frontmostApp": dispatch?["frontmostApp"] ?? NSNull(),
      "recipientProof": dispatch?["recipientProof"] ?? NSNull(),
      "interference": dispatch?["interference"] ?? NSNull(),
    ],
    "after": [
      "observationSequence": session.observation?["sequence"] ?? NSNull(),
      "targetVisibility": session.observation?["targetVisibility"] ?? "unknown",
      "accessibilityTrusted": session.observation?["accessibilityTrusted"] as Any? ?? NSNull(),
      "frontmostApp": session.observation?["frontmostApp"] ?? NSNull(),
      "interference": session.observation?["interference"] ?? NSNull(),
    ],
    "completion": [
      "status": status,
      "completedAtMs": nowUnixTimestampMs(),
      "actionEvidence": evidence,
    ],
  ]
}

func traceMcpAction(_ action: [String: Any]) -> [String: Any] {
  if action["type"] as? String == "setText" {
    var copy = action
    let text = copy.removeValue(forKey: "text") as? String ?? ""
    copy["textOmitted"] = true
    copy["characterCount"] = text.count
    return copy
  }
  return action
}

func formatMcpToolResult(
  _ result: [String: Any],
  includeImageContent: Bool = false,
  includeDiagnostics: Bool = false
) -> [String: Any] {
  var fullResult = result
  let images = mcpExtractImageContent(
    from: &fullResult,
    includeImageContent: includeImageContent
  )
  var structured = mcpCompactResult(fullResult)
  if includeDiagnostics {
    structured["debug"] = [
      "fullResult": fullResult,
    ]
  }
  let summary: [String: Any] = mcpJsonValue([
    "ok": structured["ok"] as? Bool == true,
    "tool": structured["tool"] ?? NSNull(),
    "status": structured["status"] ?? NSNull(),
    "sessionId": structured["sessionId"] ?? NSNull(),
    "policyKind": (structured["policy"] as? [String: Any])?["kind"] ?? NSNull(),
    "error": structured["error"] ?? NSNull(),
  ]) as? [String: Any] ?? [:]
  let text: String
  if let data = try? JSONSerialization.data(withJSONObject: summary, options: []),
    let encoded = String(data: data, encoding: .utf8) {
    text = encoded
  } else {
    text = "{}"
  }
  var content: [[String: Any]] = [["type": "text", "text": text]]
  content.append(contentsOf: images)
  return [
    "content": content,
    "structuredContent": structured,
    "isError": (structured["ok"] as? Bool) == false && (structured["status"] as? String) != "blocked",
  ]
}

func mcpCompactResult(_ result: [String: Any]) -> [String: Any] {
  let state = result["state"] as? [String: Any]
  let observation = state?["observation"] as? [String: Any]
  var compact: [String: Any] = [
    "protocol": "computer-use-facts-v1",
    "ok": result["ok"] as? Bool == true,
    "tool": result["tool"] ?? NSNull(),
    "status": result["status"] ?? NSNull(),
    "sessionId": result["sessionId"] ?? NSNull(),
    "error": result["error"] ?? NSNull(),
    "permissions": mcpCompactPermissions(result["permissions"]),
  ]
  if let action = result["action"] as? [String: Any] {
    compact["action"] = traceMcpAction(action)
  }
  if let policy = result["policy"] as? [String: Any] {
    compact["policy"] = mcpCompactPolicy(policy)
  }
  if state != nil {
    compact["observation"] = mcpCompactObservation(state, observation: observation)
  }
  if result["evidence"] != nil || result["audit"] != nil || result["activation"] != nil {
    compact["outcome"] = mcpCompactOutcome(result)
  }
  if let limitations = result["limitations"] as? [[String: Any]] {
    compact["limitations"] = Array(limitations.prefix(12))
  } else if let limitations = observation?["limitations"] as? [[String: Any]] {
    compact["limitations"] = Array(limitations.prefix(12))
  }
  if result["tool"] as? String == "computer.permissions_status" {
    compact["diagnostics"] = result["diagnostics"] ?? NSNull()
  }
  return mcpJsonValue(compact) as? [String: Any] ?? [:]
}

func mcpCompactPermissions(_ value: Any?) -> [String: Any] {
  let permissions = value as? [String: Any]
  return [
    "accessibilityTrusted": permissions?["accessibilityTrusted"] ?? "unknown",
    "screenRecording": permissions?["screenRecording"] ?? "unknown",
  ]
}

func mcpCompactPolicy(_ policy: [String: Any]) -> [String: Any] {
  [
    "kind": policy["kind"] ?? "unknown",
    "allowed": policy["allowed"] as? Bool == true,
    "reason": policy["reason"] ?? NSNull(),
    "riskLevel": policy["riskLevel"] ?? "unknown",
    "requiresConfirmation": policy["requiresConfirmation"] as? Bool == true,
    "confirmationSatisfied": policy["confirmationSatisfied"] as? Bool == true,
  ]
}

func mcpCompactObservation(
  _ state: [String: Any]?,
  observation: [String: Any]?
) -> [String: Any] {
  let target = state?["target"] as? [String: Any]
  let targetApp = observation?["targetApp"] as? [String: Any] ??
    state?["targetApp"] as? [String: Any]
  let frontmostApp = observation?["frontmostApp"] as? [String: Any] ??
    state?["frontmostApp"] as? [String: Any]
  let targetWindow = target?["window"] as? [String: Any] ??
    targetApp?["window"] as? [String: Any]
  var targetFact: [String: Any] = [
    "application": canonicalAppFact(targetApp),
    "window": canonicalWindowFact(targetWindow),
  ]
  if targetFact["application"] is NSNull,
    let targetIdentifier = target?["app"] as? String {
    targetFact["application"] = ["identifier": targetIdentifier]
  }
  var compact: [String: Any] = [
    "sequence": observation?["sequence"] ?? NSNull(),
    "visibility": observation?["targetVisibility"] ??
      state?["targetVisibility"] ??
      "unknown",
    "target": targetFact,
    "foregroundApplication": canonicalAppFact(frontmostApp),
    "recipientProof": mcpCompactRecipientProof(observation?["recipientProof"]),
    "limitations": Array(
      (observation?["limitations"] as? [[String: Any]] ?? []).prefix(12)
    ),
  ]
  if let screenshot = observation?["screenshot"] as? [String: Any] {
    compact["screenshot"] = mcpCompactScreenshot(screenshot)
  }
  return compact
}

func mcpCompactRecipientProof(_ value: Any?) -> Any {
  guard let proof = value as? [String: Any] else {
    return NSNull()
  }
  return [
    "kind": proof["kind"] ?? "keyboard-recipient",
    "verified": proof["verified"] as? Bool == true,
    "source": proof["source"] ?? "unavailable",
    "application": canonicalAppFact(proof["application"]),
    "window": canonicalWindowFact(proof["window"] as? [String: Any]),
    "verifiedBy": Array(
      (proof["verifiedBy"] as? [String] ?? []).prefix(8)
    ),
    "limitations": Array(
      (proof["limitations"] as? [[String: Any]] ?? []).prefix(8)
    ),
  ]
}

func mcpCompactScreenshot(_ screenshot: [String: Any]) -> [String: Any] {
  var compact: [String: Any] = [
    "mimeType": screenshot["mimeType"] ?? "image/png",
    "byteSize": screenshot["byteSize"] ?? NSNull(),
    "dataOmitted": screenshot["dataUrlOmitted"] as? Bool == true,
    "imageContentIncluded": screenshot["imageContentIncluded"] as? Bool == true,
  ]
  if let source = screenshot["imageContentSource"] {
    compact["source"] = source
  }
  if let omission = screenshot["imageContentOmitted"] {
    compact["omission"] = omission
  }
  return compact
}

func mcpCompactOutcome(_ result: [String: Any]) -> [String: Any] {
  let evidence = result["evidence"] as? [String: Any]
  let audit = result["audit"] as? [String: Any]
  let before = audit?["before"] as? [String: Any]
  let dispatch = audit?["dispatch"] as? [String: Any]
  let after = audit?["after"] as? [String: Any]
  var outcome: [String: Any] = [
    "status": result["status"] ?? "unknown",
    "ok": (evidence?["ok"] as? Bool) ?? ((result["status"] as? String) == "completed"),
    "method": evidence?["method"] ?? NSNull(),
    "matchStatus": evidence?["matchStatus"] ?? NSNull(),
    "characterCount": evidence?["characterCount"] ?? NSNull(),
    "waitMs": evidence?["waitMs"] ?? NSNull(),
    "observations": [
      "before": before?["observationSequence"] ?? NSNull(),
      "dispatch": ((evidence?["inputRecipient"] as? [String: Any])?["observationSequence"]) ??
        dispatch?["observationSequence"] ??
        NSNull(),
      "after": after?["observationSequence"] ?? NSNull(),
    ],
  ]
  if let point = evidence?["point"] as? [String: Any] {
    outcome["point"] = point
  }
  if let inputRecipient = evidence?["inputRecipient"] as? [String: Any] {
    outcome["recipient"] = mcpCompactInputRecipient(inputRecipient)
  }
  let activation = result["activation"] as? [String: Any] ??
    evidence?["activation"] as? [String: Any]
  if let activation = activation {
    outcome["activation"] = mcpCompactActivation(activation)
  }
  let matches = evidence?["matches"] as? [[String: Any]] ??
    evidence?["candidates"] as? [[String: Any]]
  if let matches = matches {
    outcome["matches"] = Array(matches.prefix(20)).map(mcpCompactControlFact)
  }
  if let matched = evidence?["matchedElement"] as? [String: Any] {
    outcome["control"] = mcpCompactControlFact(matched)
  }
  return outcome
}

func mcpCompactInputRecipient(_ recipient: [String: Any]) -> [String: Any] {
  let after = recipient["after"] as? [String: Any]
  return [
    "kind": "keyboard-recipient",
    "matchesTarget": recipient["matchesTarget"] as? Bool == true,
    "observationSequence": recipient["observationSequence"] ?? NSNull(),
    "proof": mcpCompactRecipientProof(recipient["proof"]),
    "after": [
      "observationSequence": after?["observationSequence"] ?? NSNull(),
      "proof": mcpCompactRecipientProof(after?["proof"]),
    ],
  ]
}

func mcpCompactActivation(_ activation: [String: Any]) -> [String: Any] {
  let result = activation["result"] as? [String: Any]
  let reobserved = activation["reobserved"] as? [String: Any]
  return [
    "attempted": activation["attempted"] as? Bool == true,
    "activated": result?["activated"] as? Bool == true,
    "reason": result?["reason"] ?? NSNull(),
    "waitedMs": result?["waitedMs"] ?? NSNull(),
    "reobserved": [
      "observationSequence": reobserved?["observationSequence"] ?? NSNull(),
      "visibility": reobserved?["targetVisibility"] ?? "unknown",
      "recipientProof": mcpCompactRecipientProof(reobserved?["recipientProof"]),
    ],
  ]
}

func mcpCompactControlFact(_ control: [String: Any]) -> [String: Any] {
  let role = control["role"] as? String
  let category: String
  switch role {
  case "AXButton":
    category = "button"
  case "AXComboBox", "AXSearchField", "AXTextArea", "AXTextField":
    category = "text-input"
  case "AXStaticText":
    category = "text"
  default:
    category = "unknown"
  }
  return [
    "category": category,
    "label": control["title"] ?? control["description"] ?? control["value"] ?? NSNull(),
    "bounds": control["bounds"] ?? NSNull(),
    "point": control["point"] ?? control["center"] ?? NSNull(),
    "writable": control["writable"] as? Bool == true,
    "pressable": control["pressable"] as? Bool == true,
  ]
}

func mcpExtractImageContent(
  from result: inout [String: Any],
  includeImageContent: Bool
) -> [[String: Any]] {
  guard var state = result["state"] as? [String: Any],
    var observation = state["observation"] as? [String: Any] else {
    return []
  }
  var images: [[String: Any]] = []
  if var screenshot = observation["screenshot"] as? [String: Any] {
    if let image = mcpTakeImageContent(
      from: &screenshot,
      source: "desktop",
      includeImageContent: includeImageContent
    ) {
      images.append(image)
    }
    observation["screenshot"] = screenshot
  }
  if var perception = observation["perception"] as? [String: Any],
    var windowCrop = perception["windowCrop"] as? [String: Any],
    var screenshot = windowCrop["screenshot"] as? [String: Any] {
    if let image = mcpTakeImageContent(
      from: &screenshot,
      source: "target-window",
      includeImageContent: includeImageContent
    ) {
      images.append(image)
    }
    windowCrop["screenshot"] = screenshot
    perception["windowCrop"] = windowCrop
    observation["perception"] = perception
  }
  state["observation"] = observation
  result["state"] = state
  return Array(images.prefix(2))
}

func mcpTakeImageContent(
  from screenshot: inout [String: Any],
  source: String,
  includeImageContent: Bool
) -> [String: Any]? {
  guard let dataUrl = screenshot.removeValue(forKey: "dataUrl") as? String else {
    return nil
  }
  screenshot["dataUrlOmitted"] = true
  guard includeImageContent else {
    screenshot["imageContentIncluded"] = false
    return nil
  }
  guard
    let separator = dataUrl.firstIndex(of: ","),
    dataUrl[..<separator].contains(";base64") else {
    screenshot["imageContentIncluded"] = false
    screenshot["imageContentError"] = "Screenshot data was not a supported base64 data URL."
    return nil
  }
  let data = String(dataUrl[dataUrl.index(after: separator)...])
  let mimeType = screenshot["mimeType"] as? String ?? "image/png"
  screenshot["imageContentIncluded"] = true
  screenshot["imageContentSource"] = source
  return [
    "type": "image",
    "data": data,
    "mimeType": mimeType,
    "_meta": [
      "computerUse/source": source,
      "codex/imageDetail": source == "target-window" ? "high" : "auto",
    ],
  ]
}

func writeMcpResponse(_ value: [String: Any]) {
  let ready = mcpJsonValue(value)
  if let data = try? JSONSerialization.data(withJSONObject: ready, options: []) {
    FileHandle.standardOutput.write(data)
    FileHandle.standardOutput.write("\n".data(using: .utf8)!)
    return
  }
  let fallback: [String: Any] = [
    "jsonrpc": "2.0",
    "id": value["id"] ?? NSNull(),
    "error": mcpError(-32603, "Internal error: Computer Use MCP response could not be encoded"),
  ]
  let data = try! JSONSerialization.data(withJSONObject: fallback, options: [])
  FileHandle.standardOutput.write(data)
  FileHandle.standardOutput.write("\n".data(using: .utf8)!)
}

func mcpError(_ code: Int, _ message: String) -> [String: Any] {
  ["code": code, "message": message]
}

func mcpJsonValue(_ value: Any?) -> Any {
  guard let value = value else {
    return NSNull()
  }
  let mirror = Mirror(reflecting: value)
  if mirror.displayStyle == .optional {
    guard let child = mirror.children.first else {
      return NSNull()
    }
    return mcpJsonValue(child.value)
  }
  if value is NSNull ||
    value is String ||
    value is Bool ||
    value is Int ||
    value is Int64 ||
    value is Double ||
    value is CGFloat ||
    value is NSNumber {
    return value
  }
  if let dict = value as? [String: Any] {
    var result: [String: Any] = [:]
    for (key, item) in dict {
      result[key] = mcpJsonValue(item)
    }
    return result
  }
  if let array = value as? [Any] {
    return array.map { mcpJsonValue($0) }
  }
  if JSONSerialization.isValidJSONObject(["value": value]) {
    return value
  }
  return "\(value)"
}

func mcpSessionId(_ args: [String: Any]) -> String {
  if let sessionId = args["sessionId"] as? String, !sessionId.isEmpty {
    return sessionId
  }
  return defaultMcpSessionId
}

func mcpRequiredString(_ value: Any?, _ name: String) throws -> String {
  guard let string = value as? String, !string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
    throw McpServerError(code: -32602, message: "\(name) must be a non-empty string")
  }
  return string
}

func boundedMcpInt(_ value: Any?, fallback: Int, min: Int, max: Int) -> Int {
  let resolved = Int(number(value) ?? Double(fallback))
  return Swift.min(max, Swift.max(min, resolved))
}

func nowUnixTimestampMs() -> Int64 {
  Int64((Date().timeIntervalSince1970 * 1000).rounded())
}

func mergeDictionaries(_ left: [String: Any], _ right: [String: Any]) -> [String: Any] {
  var result = left
  for (key, value) in right {
    result[key] = value
  }
  return result
}

func mcpToolDefinitions() -> [[String: Any]] {
  [
    [
      "name": "computer.start_session",
      "description": "Start a Computer Use session bound to an optional target app and return typed observation evidence.",
      "inputSchema": objectSchema([
        "app": stringSchema("Bundle identifier or app name to target."),
        "windowId": integerSchema("Optional explicit target window id. Explicit targets bypass default main-window ranking.", 1, Int.max),
        "includeScreenshotData": booleanSchema("Include bounded screenshots as native MCP image content blocks. Defaults to false."),
        "includePerception": booleanSchema("Include bounded Accessibility/window perception facts. Defaults to true."),
        "perceptionLimit": integerSchema("Maximum returned perception elements, from 0 to 80.", 0, 80),
        "confirmRisk": enumSchema(["high", "all"], "Risk confirmation level for high-risk actions in this session."),
        "planOnly": booleanSchema("Preflight side effects but block native input. Defaults to false."),
        "sessionId": stringSchema("Optional stable session id. Defaults to the server's default session."),
        "includeDiagnostics": booleanSchema("Include the full internal session result for explicit debugging. Defaults to false."),
      ]),
    ],
    [
      "name": "computer.observe",
      "description": "Observe the current Computer Use target and return screenshot, target, permission, and perception evidence.",
      "inputSchema": objectSchema([
        "sessionId": stringSchema("Session id returned by computer.start_session."),
        "app": stringSchema("Optional app target if the session must be created first."),
        "windowId": integerSchema("Optional explicit target window id. Explicit targets bypass default main-window ranking.", 1, Int.max),
        "includeScreenshotData": booleanSchema("Include bounded screenshots as native MCP image content blocks. Defaults to false."),
        "includePerception": booleanSchema("Include bounded Accessibility/window perception facts. Defaults to true."),
        "perceptionLimit": integerSchema("Maximum returned perception elements, from 0 to 80.", 0, 80),
        "includeDiagnostics": booleanSchema("Include the full internal session result for explicit debugging. Defaults to false."),
      ]),
    ],
    [
      "name": "computer.find_text",
      "description": "Find visible text in the current Computer Use observation. Blocks with typed policy evidence when Accessibility is not trusted.",
      "inputSchema": objectSchema([
        "text": stringSchema("Visible text to find."),
        "maxMatches": integerSchema("Maximum matches to return, from 1 to 20.", 1, 20),
        "sessionId": stringSchema("Session id returned by computer.start_session."),
        "includeScreenshotData": booleanSchema("Include bounded screenshots as native MCP image content blocks. Defaults to false."),
        "includeDiagnostics": booleanSchema("Include the full internal session result for explicit debugging. Defaults to false."),
      ], required: ["text"]),
    ],
    [
      "name": "computer.act",
      "description": "Run a typed Computer Use action through the shared safety policy, permission gate, and audit trail.",
      "inputSchema": objectSchema([
        "action": ["type": "object", "description": "Computer Use action, for example move/click/type/key/hotkey/drag/wait/clickText/pressText/setText. setText and pressText default to visualization:\"targetBound\": they show proxy cursor/action proof in Morpheus while honestly reporting nativeExecution:\"backgroundAX\" for target-bound Accessibility set-value/press, including background targets without moving the macOS system cursor.", "additionalProperties": true],
        "sessionId": stringSchema("Session id returned by computer.start_session."),
        "includeScreenshotData": booleanSchema("Include bounded screenshots as native MCP image content blocks. Defaults to false."),
        "includeDiagnostics": booleanSchema("Include the full internal session result for explicit debugging. Defaults to false."),
      ], required: ["action"]),
    ],
    [
      "name": "computer.stop",
      "description": "Stop a Computer Use session and clean up temporary screenshot/overlay state.",
      "inputSchema": objectSchema([
        "sessionId": stringSchema("Session id returned by computer.start_session."),
        "includeScreenshotData": booleanSchema("Include bounded screenshots as native MCP image content blocks. Defaults to false."),
        "includeDiagnostics": booleanSchema("Include the full internal session result for explicit debugging. Defaults to false."),
      ]),
    ],
    [
      "name": "computer.permissions_status",
      "description": "Report the Computer Use MCP helper permission subject and optional read-only observation status.",
      "inputSchema": objectSchema([
        "app": stringSchema("Optional app target to use for the diagnostic observation."),
        "includeObservation": booleanSchema("Run a read-only observe to report Screen Recording and Accessibility evidence. Defaults to true."),
        "includeScreenshotData": booleanSchema("Include bounded screenshots as native MCP image content blocks in the diagnostic result. Defaults to false."),
        "includePerception": booleanSchema("Include bounded Accessibility/window perception facts. Defaults to true."),
        "perceptionLimit": integerSchema("Maximum returned perception elements, from 0 to 80.", 0, 80),
        "includeDiagnostics": booleanSchema("Include the full internal session result for explicit debugging. Defaults to false."),
      ]),
    ],
  ]
}

func objectSchema(_ properties: [String: Any], required: [String] = []) -> [String: Any] {
  ["type": "object", "properties": properties, "required": required, "additionalProperties": false]
}

func stringSchema(_ description: String) -> [String: Any] {
  ["type": "string", "description": description]
}

func booleanSchema(_ description: String) -> [String: Any] {
  ["type": "boolean", "description": description]
}

func integerSchema(_ description: String, _ minimum: Int, _ maximum: Int) -> [String: Any] {
  ["type": "integer", "description": description, "minimum": minimum, "maximum": maximum]
}

func enumSchema(_ values: [String], _ description: String) -> [String: Any] {
  ["type": "string", "enum": values, "description": description]
}

func dispatch(_ command: String, _ object: [String: Any]) {
  switch command {
  case "screenshot":
    captureScreenshot(object)
  case "observe":
    observe(object)
  case "activate":
    activate(object)
  case "move":
    move(object)
  case "click":
    click(object)
  case "doubleClick":
    doubleClick(object)
  case "rightClick":
    rightClick(object)
  case "scroll":
    scroll(object)
  case "type":
    typeText(object)
  case "setText":
    setText(object)
  case "pressText":
    pressText(object)
  case "key":
    pressKey(object)
  case "hotkey":
    pressHotkey(object)
  case "drag":
    drag(object)
  default:
    error("Unsupported command: \(command)")
  }
}

#if !COMPUTER_USE_LIBRARY
if CommandLine.arguments.count > 1 && CommandLine.arguments[1] == "mcp-server" {
  runMcpServer()
  exit(0)
}

if CommandLine.arguments.count > 1 && CommandLine.arguments[1] == "service" {
  let socketPath = CommandLine.arguments.count > 2 ? CommandLine.arguments[2] : defaultServiceSocketPath()
  runService(socketPath: socketPath)
}

if CommandLine.arguments.count > 3 && CommandLine.arguments[1] == "ipc-command" {
  let request = ipcRequest(CommandLine.arguments[2])
  injectedPayload = request.payload
  redirectStandardOutput(to: CommandLine.arguments[3])
  dispatch(request.command, request.payload)
  exit(0)
}

if CommandLine.arguments.count <= 1 && launchMcpServerIfAvailable() {
  exit(0)
}

let command = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "observe"
let object = payload()
dispatch(command, object)
#endif
