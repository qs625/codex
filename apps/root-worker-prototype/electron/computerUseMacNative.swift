import AppKit
import ApplicationServices
import Carbon.HIToolbox
import CryptoKit
import Darwin
import Foundation
import ScreenCaptureKit
import Security

let nativeCommandResultBoxKey = "morpheus.computer-use.native-result-box"

final class NativeCommandResultBox {
  var result: [String: Any]?

  func capture(_ value: Any) {
    if let object = mcpJsonValue(value) as? [String: Any] {
      result = object
    } else {
      result = [
        "ok": false,
        "error": "Native command returned a non-object result",
      ]
    }
  }
}

func json(_ value: Any) {
  if let box = Thread.current.threadDictionary[
    nativeCommandResultBoxKey
  ] as? NativeCommandResultBox {
    box.capture(value)
    return
  }
  let data = try! JSONSerialization.data(withJSONObject: mcpJsonValue(value), options: [])
  FileHandle.standardOutput.write(data)
  FileHandle.standardOutput.write("\n".data(using: .utf8)!)
}

struct NativeCommandError: Error {
  let result: [String: Any]

  init(_ message: String, details: [String: Any] = [:]) {
    var result = details
    result["ok"] = false
    result["error"] = message
    self.result = result
  }
}

func targetBoundActionError(
  _ message: String,
  method: String,
  query: String? = nil,
  matchStatus: String? = nil,
  candidates: [[String: Any]] = []
) -> NativeCommandError {
  var result: [String: Any] = [
    "ok": false,
    "error": message,
    "method": method,
    "dispatchMode": "unsupported",
    "dispatched": false,
  ]
  if let query = query {
    result["query"] = query
  }
  if let matchStatus = matchStatus {
    result["matchStatus"] = matchStatus
  }
  if !candidates.isEmpty {
    result["candidates"] = candidates
  }
  return NativeCommandError(message, details: result)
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

func currentCodeSigningIdentity() -> [String: Any] {
  var dynamicCode: SecCode?
  guard SecCodeCopySelf([], &dynamicCode) == errSecSuccess,
    let dynamicCode = dynamicCode
  else {
    return ["status": "unavailable"]
  }
  var staticCode: SecStaticCode?
  guard SecCodeCopyStaticCode(dynamicCode, [], &staticCode) == errSecSuccess,
    let staticCode = staticCode
  else {
    return ["status": "unavailable"]
  }
  var information: CFDictionary?
  let infoStatus = SecCodeCopySigningInformation(
    staticCode,
    SecCSFlags(rawValue: kSecCSSigningInformation),
    &information
  )
  var result: [String: Any] = ["status": infoStatus == errSecSuccess ? "available" : "unavailable"]
  if let info = information as? [String: Any] {
    result["identifier"] = info[kSecCodeInfoIdentifier as String]
    result["teamIdentifier"] = info[kSecCodeInfoTeamIdentifier as String]
    if let unique = info[kSecCodeInfoUnique as String] as? Data {
      result["cdHash"] = unique.map { String(format: "%02x", $0) }.joined()
    }
  }
  var requirement: SecRequirement?
  if SecCodeCopyDesignatedRequirement(staticCode, [], &requirement) == errSecSuccess,
    let requirement = requirement {
    var requirementText: CFString?
    if SecRequirementCopyString(requirement, [], &requirementText) == errSecSuccess,
      let requirementText = requirementText {
      result["designatedRequirement"] = requirementText as String
    }
  }
  return result
}

func trim(_ value: String) -> String {
  return value.trimmingCharacters(in: .whitespacesAndNewlines)
}

func writeAll(
  _ data: Data,
  to fd: Int32,
  deadline: UInt64? = nil
) -> Bool {
  data.withUnsafeBytes { buffer in
    guard let base = buffer.baseAddress else {
      return data.isEmpty
    }
    var offset = 0
    while offset < data.count {
      if let deadline = deadline,
        !waitForSocket(fd, events: Int16(POLLOUT), deadline: deadline) {
        return false
      }
      let count = Darwin.write(fd, base.advanced(by: offset), data.count - offset)
      if count > 0 {
        offset += count
        continue
      }
      if count < 0 && errno == EINTR {
        continue
      }
      if count < 0 && (errno == EAGAIN || errno == EWOULDBLOCK) {
        continue
      }
      return false
    }
    return true
  }
}

func readServiceLine(
  from fd: Int32,
  deadline: UInt64? = nil
) -> String? {
  var bytes: [UInt8] = []
  var buffer = [UInt8](repeating: 0, count: 4096)
  while true {
    if let deadline = deadline,
      !waitForSocket(fd, events: Int16(POLLIN), deadline: deadline) {
      return nil
    }
    let count = Darwin.read(fd, &buffer, buffer.count)
    if count < 0 && errno == EINTR {
      continue
    }
    if count < 0 && (errno == EAGAIN || errno == EWOULDBLOCK) {
      continue
    }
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

let computerUseSocketTimeoutMs: Int32 = 1_500

func monotonicNanoseconds() -> UInt64 {
  var value = timespec()
  guard clock_gettime(CLOCK_MONOTONIC, &value) == 0 else {
    return 0
  }
  return UInt64(value.tv_sec) * 1_000_000_000 + UInt64(value.tv_nsec)
}

func socketDeadline(timeoutMs: Int32 = computerUseSocketTimeoutMs) -> UInt64 {
  let now = monotonicNanoseconds()
  guard now > 0 else {
    return 0
  }
  return now + UInt64(max(0, timeoutMs)) * 1_000_000
}

func remainingSocketTimeoutMs(_ deadline: UInt64) -> Int32 {
  let now = monotonicNanoseconds()
  guard now < deadline else {
    return 0
  }
  let remainingNanoseconds = deadline - now
  let roundedUpMs = (remainingNanoseconds + 999_999) / 1_000_000
  return Int32(min(roundedUpMs, UInt64(Int32.max)))
}

func waitForSocket(
  _ fd: Int32,
  events: Int16,
  deadline: UInt64
) -> Bool {
  while true {
    let timeoutMs = remainingSocketTimeoutMs(deadline)
    guard timeoutMs > 0 else {
      return false
    }
    var descriptor = pollfd(fd: fd, events: events, revents: 0)
    let result = Darwin.poll(&descriptor, 1, timeoutMs)
    if result < 0 && errno == EINTR {
      continue
    }
    guard result > 0 else {
      return false
    }
    if descriptor.revents & events != 0 {
      return true
    }
    if events == Int16(POLLIN), descriptor.revents & Int16(POLLHUP) != 0 {
      return true
    }
    return false
  }
}

func configureSocketNoSigPipe(_ fd: Int32) -> Bool {
  var enabled: Int32 = 1
  return setsockopt(
    fd,
    SOL_SOCKET,
    SO_NOSIGPIPE,
    &enabled,
    socklen_t(MemoryLayout<Int32>.size)
  ) == 0
}

func connectUnixSocket(
  _ fd: Int32,
  path: String,
  deadline: UInt64
) -> Bool {
  let originalFlags = fcntl(fd, F_GETFL, 0)
  guard configureSocketNoSigPipe(fd),
    originalFlags >= 0,
    fcntl(fd, F_SETFL, originalFlags | O_NONBLOCK) == 0 else {
    return false
  }
  var address = sockaddrForUnixPath(path)
  let result = withUnsafePointer(to: &address) { pointer in
    pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { socketAddress in
      Darwin.connect(fd, socketAddress, socklen_t(MemoryLayout<sockaddr_un>.size))
    }
  }
  if result == 0 {
    return true
  }
  guard errno == EINPROGRESS else {
    return false
  }
  guard waitForSocket(fd, events: Int16(POLLOUT), deadline: deadline) else {
    return false
  }
  var socketError: Int32 = 0
  var errorSize = socklen_t(MemoryLayout<Int32>.size)
  guard getsockopt(fd, SOL_SOCKET, SO_ERROR, &socketError, &errorSize) == 0,
    socketError == 0 else {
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

func number(_ value: Any?) -> Double? {
  if let value = value as? Double { return value }
  if let value = value as? Int { return Double(value) }
  if let value = value as? NSNumber { return value.doubleValue }
  if let value = value as? String { return Double(value) }
  return nil
}

func axString(_ element: AXUIElement, _ attribute: String) -> String? {
  var value: CFTypeRef?
  if AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success {
    return value as? String
  }
  return nil
}

func isStringAXValue(_ value: CFTypeRef?) -> Bool {
  guard let value = value else { return false }
  return CFGetTypeID(value) == CFStringGetTypeID()
}

func axHasStringValue(_ element: AXUIElement, _ attribute: String) -> Bool {
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success else {
    return false
  }
  return isStringAXValue(value)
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
  axSupportsAction(element, kAXPressAction as String)
}

func coordinateActionKind(
  role: String?,
  pressable: Bool,
  writable: Bool
) -> String? {
  let textInputs = Set(["AXComboBox", "AXSearchField", "AXTextArea", "AXTextField"])
  if writable, textInputs.contains(role ?? "") {
    return "focus"
  }
  let actions = Set([
    "AXButton", "AXCheckBox", "AXLink", "AXMenuButton",
    "AXMenuItem", "AXPopUpButton", "AXRadioButton",
  ])
  if pressable, actions.contains(role ?? "") {
    return "press"
  }
  return nil
}

enum CoordinateTraversalClassification {
  case supportedAction(String)
  case unsupportedActionable
  case continueTraversal
}

struct CoordinateTraversalUpdate {
  let conflictingRole: Bool
  let acceptsSupportedAction: Bool
}

func coordinateTraversalUpdate(
  conflictingRole: Bool,
  hasTarget: Bool,
  classification: CoordinateTraversalClassification
) -> CoordinateTraversalUpdate {
  switch classification {
  case .unsupportedActionable:
    return CoordinateTraversalUpdate(
      conflictingRole: true,
      acceptsSupportedAction: false
    )
  case .supportedAction:
    return CoordinateTraversalUpdate(
      conflictingRole: conflictingRole,
      acceptsSupportedAction: !conflictingRole && !hasTarget
    )
  case .continueTraversal:
    return CoordinateTraversalUpdate(
      conflictingRole: conflictingRole,
      acceptsSupportedAction: false
    )
  }
}

func coordinateTraversalClassification(
  role: String?,
  pressable: Bool,
  writable: Bool,
  depth: Int,
  matchesTargetWindowBounds: Bool
) -> CoordinateTraversalClassification {
  if let action = coordinateActionKind(
    role: role,
    pressable: pressable,
    writable: writable
  ) {
    return .supportedAction(action)
  }
  guard pressable || writable else {
    return .continueTraversal
  }
  let fullWindowContainerRoles = Set(["AXGroup", "AXScrollArea", "AXWebArea"])
  return depth > 0 &&
    matchesTargetWindowBounds &&
    fullWindowContainerRoles.contains(role ?? "")
    ? .continueTraversal
    : .unsupportedActionable
}

func coordinateRectsMatch(
  _ lhs: [String: Double]?,
  _ rhs: [String: Double]?,
  tolerance: Double = 2
) -> Bool {
  guard
    let lhs = lhs,
    let rhs = rhs,
    let lhsX = lhs["x"],
    let lhsY = lhs["y"],
    let lhsWidth = lhs["width"],
    let lhsHeight = lhs["height"],
    let rhsX = rhs["x"],
    let rhsY = rhs["y"],
    let rhsWidth = rhs["width"],
    let rhsHeight = rhs["height"]
  else {
    return false
  }
  return abs(lhsX - rhsX) <= tolerance &&
    abs(lhsY - rhsY) <= tolerance &&
    abs(lhsWidth - rhsWidth) <= tolerance &&
    abs(lhsHeight - rhsHeight) <= tolerance
}

func axSupportsAction(_ element: AXUIElement, _ action: String) -> Bool {
  var value: CFArray?
  guard AXUIElementCopyActionNames(element, &value) == .success,
        let actions = value as? [String] else {
    return false
  }
  return actions.contains(action)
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

func focusedUIElement(pid: pid_t) -> AXUIElement? {
  let app = AXUIElementCreateApplication(pid)
  var value: CFTypeRef?
  guard AXUIElementCopyAttributeValue(
    app,
    kAXFocusedUIElementAttribute as CFString,
    &value
  ) == .success, let value = value,
    CFGetTypeID(value) == AXUIElementGetTypeID() else {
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

func normalizedAccessibilityText(_ value: String?) -> String? {
  guard let value = value else {
    return nil
  }
  let compatibilityNormalized = value.precomposedStringWithCompatibilityMapping
  let filtered = compatibilityNormalized.unicodeScalars.map { scalar -> String in
    if CharacterSet.whitespacesAndNewlines.contains(scalar) {
      return " "
    }
    switch scalar.properties.generalCategory {
    case .control, .format:
      return ""
    default:
      return String(scalar)
    }
  }.joined()
  let trimmed = filtered
    .components(separatedBy: .whitespacesAndNewlines)
    .filter { !$0.isEmpty }
    .joined(separator: " ")
  guard !trimmed.isEmpty else {
    return nil
  }
  return trimmed
}

func normalizedAccessibilityMatchText(_ value: String?) -> String? {
  return normalizedAccessibilityText(value)?.lowercased()
}

func boundedText(_ value: String?, _ maxLength: Int = 160) -> String? {
  guard let trimmed = normalizedAccessibilityText(value) else {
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

func accessibilityCandidateMatchingTextKeys(
  _ candidate: [String: Any],
  normalizedQuery: String
) -> [String] {
  guard !normalizedQuery.isEmpty else {
    return []
  }
  return ["title", "value", "description"].filter {
    guard let value = normalizedAccessibilityMatchText(candidate[$0] as? String) else {
      return false
    }
    return value.contains(normalizedQuery)
  }
}

func accessibilityCandidateSelector(
  _ candidate: [String: Any],
  query: String
) -> [String: Any] {
  var selector: [String: Any] = [
    "version": "ax-candidate-selector-v1",
  ]
  selector["role"] = candidate["role"]
  selector["subrole"] = candidate["subrole"]
  let normalizedQuery = normalizedAccessibilityMatchText(query) ?? ""
  for key in accessibilityCandidateMatchingTextKeys(
    candidate,
    normalizedQuery: normalizedQuery
  ) {
    if let normalizedValue = normalizedAccessibilityMatchText(candidate[key] as? String) {
      selector[key] = normalizedValue
    }
  }
  selector["bounds"] = candidate["bounds"]
  return selector
}

func isValidAccessibilityCandidateSelector(_ selector: [String: Any]) -> Bool {
  guard selector["version"] as? String == "ax-candidate-selector-v1",
    let role = selector["role"] as? String,
    !role.isEmpty,
    let bounds = selector["bounds"] as? [String: Any],
    number(bounds["x"]) != nil,
    number(bounds["y"]) != nil,
    let width = number(bounds["width"]),
    width > 0,
    let height = number(bounds["height"]),
    height > 0
  else {
    return false
  }
  return ["title", "value", "description"].contains {
    guard let value = selector[$0] as? String else {
      return false
    }
    return normalizedAccessibilityMatchText(value) == value && !value.isEmpty
  }
}

func accessibilityBoundsMatch(_ left: Any?, _ right: Any?) -> Bool {
  guard
    let left = left as? [String: Any],
    let right = right as? [String: Any]
  else {
    return left == nil && right == nil
  }
  for key in ["x", "y", "width", "height"] {
    guard let lhs = number(left[key]), let rhs = number(right[key]), abs(lhs - rhs) < 2 else {
      return false
    }
  }
  return true
}

func accessibilityCandidateMatchesSelector(
  _ candidate: [String: Any],
  selector: [String: Any]
) -> Bool {
  guard selector["version"] as? String == "ax-candidate-selector-v1" else {
    return false
  }
  for key in ["role", "subrole"] {
    if let expected = selector[key] as? String,
       (candidate[key] as? String) != expected {
      return false
    }
  }
  for key in ["title", "value", "description"] {
    if let expected = selector[key] as? String,
       normalizedAccessibilityMatchText(candidate[key] as? String) != expected {
      return false
    }
  }
  return accessibilityBoundsMatch(candidate["bounds"], selector["bounds"])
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

func matchingAccessibilityElements(
  window: AXUIElement,
  query: String,
  limit: Int,
  requireWritable: Bool = false,
  requirePressable: Bool = false,
  selector: [String: Any]? = nil
) -> (matches: [(AXUIElement, [String: Any])], truncated: Bool) {
  var matches: [(AXUIElement, [String: Any])] = []
  var queue: [(AXUIElement, Int)] = [(window, 0)]
  var visited = 0
  let normalizedQuery = normalizedAccessibilityMatchText(query) ?? ""
  while !queue.isEmpty && visited < 600 {
    let (element, depth) = queue.removeFirst()
    visited += 1
    if let candidate = axElementCandidate(element),
       !normalizedQuery.isEmpty,
       !accessibilityCandidateMatchingTextKeys(
         candidate,
         normalizedQuery: normalizedQuery
       ).isEmpty,
       (!requireWritable || candidate["writable"] as? Bool == true),
       (!requirePressable || candidate["pressable"] as? Bool == true),
       (selector == nil || accessibilityCandidateMatchesSelector(candidate, selector: selector!)) {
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

func matchingWritableElements(
  window: AXUIElement,
  query: String,
  limit: Int,
  selector: [String: Any]? = nil
) -> (matches: [(AXUIElement, [String: Any])], truncated: Bool) {
  return matchingAccessibilityElements(
    window: window,
    query: query,
    limit: limit,
    requireWritable: true,
    selector: selector
  )
}

func matchingPressableElements(
  window: AXUIElement,
  query: String,
  limit: Int
) -> (matches: [(AXUIElement, [String: Any])], truncated: Bool) {
  return matchingAccessibilityElements(
    window: window,
    query: query,
    limit: limit,
    requirePressable: true
  )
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
  } else if !trusted, let explicitWindowId = explicitWindowId,
    let selected = mcpWindowServerWindows(pid: app.processIdentifier).first(where: {
      number($0["windowId"]).map(Int.init) == explicitWindowId
    }) {
    result["window"] = selected
    result["windowSelection"] = [
      "source": "window-server",
      "candidateCount": 1,
      "transientCandidateCount": 0,
      "explicitWindowId": explicitWindowId,
    ]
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

func liveRunningApplications() -> [NSRunningApplication] {
  var applications = NSWorkspace.shared.runningApplications.filter { !$0.isTerminated }
  guard let windowFacts = CGWindowListCopyWindowInfo(
    [.optionOnScreenOnly, .excludeDesktopElements],
    kCGNullWindowID
  ) as? [[String: Any]] else {
    return applications
  }
  let windowOwnerProcessIdentifiers = Set(windowFacts.compactMap { fact -> pid_t? in
    guard let value = number(fact[kCGWindowOwnerPID as String]) else {
      return nil
    }
    let processIdentifier = pid_t(value)
    return processIdentifier > 0 ? processIdentifier : nil
  })
  var refreshedApplications: [pid_t: NSRunningApplication] = [:]
  for processIdentifier in windowOwnerProcessIdentifiers.sorted() {
    guard let application = NSRunningApplication(processIdentifier: processIdentifier),
      !application.isTerminated else {
      continue
    }
    refreshedApplications[processIdentifier] = application
  }
  applications = applications.compactMap { cachedApplication in
    let processIdentifier = cachedApplication.processIdentifier
    guard windowOwnerProcessIdentifiers.contains(processIdentifier) else {
      return cachedApplication
    }
    return refreshedApplications.removeValue(forKey: processIdentifier)
  }
  for processIdentifier in refreshedApplications.keys.sorted() {
    guard let application = refreshedApplications[processIdentifier] else {
      continue
    }
    applications.append(application)
  }
  return applications
}

func targetApplication(_ identifier: String?) -> NSRunningApplication? {
  guard let identifier = identifier else { return nil }
  return liveRunningApplications().first { app in
    appMatches(app, identifier)
  }
}

func matchingApplications(app: String?, bundle: String?) -> [NSRunningApplication] {
  liveRunningApplications().filter { candidate in
    guard candidate.activationPolicy == .regular else { return false }
    if let bundle = bundle, candidate.bundleIdentifier != bundle {
      return false
    }
    if let app = app, !appMatches(candidate, app) {
      return false
    }
    return app != nil || bundle != nil || candidate.localizedName != nil
  }
}

func applicationInventory(_ object: [String: Any]) -> [String: Any] {
  let appFilter = object["app"] as? String
  let bundleFilter = object["bundle"] as? String
  let windowFilter = number(object["windowId"]).map(Int.init)
  let trusted = AXIsProcessTrusted()
  var apps: [[String: Any]] = []
  for app in matchingApplications(app: appFilter, bundle: bundleFilter) {
    var windows: [[String: Any]] = []
    if trusted {
      windows = windowElements(pid: app.processIdentifier)
        .map { windowSummary($0, pid: app.processIdentifier) }
        .filter { summary in
          windowFilter == nil ||
            number(summary["windowId"]).map(Int.init) == windowFilter
        }
    }
    if windowFilter != nil && windows.isEmpty {
      continue
    }
    var fact: [String: Any] = [
      "processIdentifier": Int(app.processIdentifier),
      "windows": windows,
    ]
    fact["name"] = app.localizedName
    fact["bundleIdentifier"] = app.bundleIdentifier
    apps.append(fact)
  }
  let requested = appFilter != nil || bundleFilter != nil || windowFilter != nil
  let status = apps.isEmpty ? "not-found" : apps.count == 1 ? "unique" : "ambiguous"
  return [
    "apps": apps,
    "appCount": apps.count,
    "windowCount": apps.reduce(0) { $0 + (($1["windows"] as? [[String: Any]])?.count ?? 0) },
    "accessibilityTrusted": trusted,
    "screenRecordingGranted": CGPreflightScreenCaptureAccess(),
    "resolution": [
      "requested": requested,
      "status": status,
      "matchCount": apps.count,
      "app": appFilter as Any,
      "bundle": bundleFilter as Any,
      "windowId": windowFilter as Any,
    ],
  ]
}

func mcpProcessStartedAtMs(_ app: NSRunningApplication) -> Int64? {
  app.launchDate.map { Int64(($0.timeIntervalSince1970 * 1_000).rounded()) }
}

func mcpWindowServerWindows(pid: pid_t) -> [[String: Any]] {
  guard let values = CGWindowListCopyWindowInfo(
    [.optionOnScreenOnly, .excludeDesktopElements],
    kCGNullWindowID
  ) as? [[String: Any]] else {
    return []
  }
  return values.compactMap { value in
    guard pid_t(number(value[kCGWindowOwnerPID as String]) ?? -1) == pid,
      let windowId = number(value[kCGWindowNumber as String]).map(Int.init),
      windowId > 0,
      let rawBounds = value[kCGWindowBounds as String] as? [String: Any],
      let x = number(rawBounds["X"]),
      let y = number(rawBounds["Y"]),
      let width = number(rawBounds["Width"]),
      let height = number(rawBounds["Height"]),
      width > 0,
      height > 0 else {
      return nil
    }
    return [
      "windowId": windowId,
      "title": value[kCGWindowName as String] as Any,
      "bounds": ["x": x, "y": y, "width": width, "height": height],
      "minimized": false,
      "source": "window-server",
    ]
  }
}

func mcpInventory(_ args: [String: Any]) -> [String: Any] {
  let appFilter = args["app"] as? String
  let bundleFilter = args["bundle"] as? String
  let windowFilter = number(args["windowId"]).map(Int.init)
  let trusted = AXIsProcessTrusted()
  let issuedAtMs = nowUnixTimestampMs()
  var appFacts: [[String: Any]] = []
  for app in matchingApplications(app: appFilter, bundle: bundleFilter) {
    guard let bundleIdentifier = app.bundleIdentifier,
      let processStartedAtMs = mcpProcessStartedAtMs(app) else {
      continue
    }
    let axWindows = trusted
      ? windowElements(pid: app.processIdentifier).map {
        windowSummary($0, pid: app.processIdentifier)
      }
      : []
    let candidates = axWindows.isEmpty
      ? mcpWindowServerWindows(pid: app.processIdentifier)
      : axWindows
    let filtered = candidates.filter { summary in
      windowFilter == nil ||
        number(summary["windowId"] ?? summary["id"]).map(Int.init) == windowFilter
    }
    if filtered.isEmpty {
      continue
    }
    let windows = filtered.compactMap { summary -> [String: Any]? in
      guard let windowId = number(summary["windowId"] ?? summary["id"]).map(Int.init),
        windowId > 0,
        let geometry = mcpWindowBounds(summary) ??
          (summary["bounds"] as? [String: Any]) else {
        return nil
      }
      let capability = McpTargetCapability(
        processIdentifier: app.processIdentifier,
        processStartedAtMs: processStartedAtMs,
        bundleIdentifier: bundleIdentifier,
        windowId: windowId,
        geometry: geometry,
        issuedAtMs: issuedAtMs,
        expiresAtMs: issuedAtMs + mcpTargetCapabilityTtlMs
      )
      guard let token = try? mcpEncodeTargetRef(capability) else {
        return nil
      }
      return [
        "title": summary["title"] ?? NSNull(),
        "bounds": geometry,
        "targetRef": token,
        "windowId": windowId,
      ]
    }
    guard !windows.isEmpty else {
      continue
    }
    appFacts.append([
      "name": app.localizedName as Any,
      "bundleIdentifier": bundleIdentifier,
      "processIdentifier": Int(app.processIdentifier),
      "processStartedAtMs": processStartedAtMs,
      "windows": windows,
    ])
  }
  return [
    "apps": appFacts,
    "appCount": appFacts.count,
    "windowCount": appFacts.reduce(0) {
      $0 + (($1["windows"] as? [[String: Any]])?.count ?? 0)
    },
    "accessibilityTrusted": trusted,
    "screenRecordingGranted": CGPreflightScreenCaptureAccess(),
    "targetCapabilityTtlMs": mcpTargetCapabilityTtlMs,
  ]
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
  return liveRunningApplications().first { $0.processIdentifier == pid }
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
  let axDetail = object["axDetail"] as? String == "full" ? "full" : "bounded"
  let perceptionLimit = axDetail == "full"
    ? 400
    : min(max(Int(number(object["perceptionLimit"]) ?? 40), 0), 80)
  let cursor = CGEvent(source: nil)?.location ?? CGPoint.zero
  let frontmostResolution = resolvedFrontmost()
  let frontmost = frontmostResolution.app
  var frontmostApp: [String: Any] = [:]
  if let app = frontmost {
    frontmostApp = appSummary(app, trusted: trusted, frontmost: true)
  }
  let targetIdentifier = object["targetApp"] as? String
  let targetPid = number(object["targetPid"]).map(pid_t.init)
  let targetWindowId = number(object["targetWindowId"]).map(Int.init)
  let targetMatches = liveRunningApplications().filter { candidate in
    guard candidate.activationPolicy == .regular else { return false }
    if let targetPid = targetPid, candidate.processIdentifier != targetPid {
      return false
    }
    if let targetIdentifier = targetIdentifier, !appMatches(candidate, targetIdentifier) {
      return false
    }
    return targetPid != nil || targetIdentifier != nil
  }
  let target = targetMatches.count == 1 ? targetMatches[0] : nil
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
    "screenRecordingGranted": CGPreflightScreenCaptureAccess(),
  ]
  if let targetApp = targetApp {
    response["targetApp"] = targetApp
  }
  if let targetWindowId = targetWindowId {
    response["targetWindowId"] = targetWindowId
  }
  let requestedMatches = targetMatches
  let resolutionStatus: String
  if targetIdentifier == nil {
    resolutionStatus = targetApp == nil ? "not-found" : "implicit-frontmost"
  } else if requestedMatches.isEmpty {
    resolutionStatus = "not-found"
  } else if requestedMatches.count > 1 {
    resolutionStatus = "ambiguous"
  } else if targetWindowId != nil &&
      number(targetApp?["window"].flatMap { ($0 as? [String: Any])?["windowId"] }).map(Int.init) != targetWindowId {
    resolutionStatus = "window-not-found"
  } else {
    resolutionStatus = "unique"
  }
  response["resolution"] = [
    "status": resolutionStatus,
    "matchCount": requestedMatches.count,
    "requestedApp": targetIdentifier as Any,
    "requestedWindowId": targetWindowId as Any,
    "application": canonicalAppFact(targetApp),
    "window": canonicalWindowFact(targetApp?["window"] as? [String: Any]),
  ]
  if let interference = frontmostResolution.interference {
    response["interference"] = interference
  }
  let limitations: [[String: String]] = []
  var perception: [String: Any] = [
    "enabled": includePerception,
    "source": "macos-accessibility",
    "detail": axDetail,
    "hardCap": axDetail == "full" ? 400 : 80,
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
  perception["truncated"] = perceptionLimitations.contains {
    ($0["code"] ?? "").contains("truncated")
  }
  response["perception"] = perception
  if !limitations.isEmpty {
    response["limitations"] = limitations
  }
  json(response)
}

func permissionsStatus() {
  json([
    "ok": true,
    "accessibilityTrusted": AXIsProcessTrusted(),
    "screenRecording": CGPreflightScreenCaptureAccess()
      ? "granted"
      : "not-granted",
  ])
}

let supportedDispatchModes = Set([
  "target-bound-background",
  "verified-foreground-fallback",
  "unsupported",
])

func unsupportedDispatch(
  _ message: String,
  method: String,
  visibility: String = "unknown",
  code: String = "target-bound-action-unsupported",
  extra: [String: Any] = [:]
) {
  var result: [String: Any] = [
    "ok": false,
    "method": method,
    "targetVisibility": visibility,
    "dispatchMode": "unsupported",
    "dispatched": false,
    "limitation": ["code": code, "message": message],
  ]
  for (key, value) in extra {
    result[key] = value
  }
  json(result)
}

struct ForegroundTransitionResolution {
  let resolution: String
  let systemFocusedPid: pid_t?
  let workspaceFrontmostPid: pid_t?
  let disagreement: Bool
  let verifiedBy: [String]
}

func resolveForegroundTransition(
  systemFocusedPid: pid_t?,
  workspaceFrontmostPid: pid_t?,
  targetPid: pid_t,
  sourcePid: pid_t?
) -> ForegroundTransitionResolution {
  let available = [systemFocusedPid, workspaceFrontmostPid].compactMap { $0 }
  let disagreement = systemFocusedPid != nil &&
    workspaceFrontmostPid != nil &&
    systemFocusedPid != workspaceFrontmostPid
  var verifiedBy: [String] = []
  if systemFocusedPid == targetPid {
    verifiedBy.append("system-focused-application")
  }
  if workspaceFrontmostPid == targetPid {
    verifiedBy.append("workspace-frontmost-application")
  }
  let resolution: String
  if available.contains(targetPid) {
    resolution = "target"
  } else if let sourcePid,
    !available.isEmpty,
    available.allSatisfy({ $0 == sourcePid }) {
    resolution = "source"
  } else if available.isEmpty {
    resolution = "unknown"
  } else {
    let thirdParty = available.filter {
      $0 != targetPid && (sourcePid == nil || $0 != sourcePid)
    }
    if thirdParty.count == available.count &&
      Set(thirdParty).count == 1 {
      resolution = "unexpected"
    } else {
      resolution = "transition"
    }
  }
  if disagreement {
    verifiedBy.append("foreground-source-transition")
  }
  return ForegroundTransitionResolution(
    resolution: resolution,
    systemFocusedPid: systemFocusedPid,
    workspaceFrontmostPid: workspaceFrontmostPid,
    disagreement: disagreement,
    verifiedBy: verifiedBy
  )
}

func currentForegroundTransition(
  targetPid: pid_t,
  sourcePid: pid_t?
) -> ForegroundTransitionResolution {
  resolveForegroundTransition(
    systemFocusedPid: accessibilityFocusedApplication()?.processIdentifier,
    workspaceFrontmostPid:
      NSWorkspace.shared.frontmostApplication?.processIdentifier,
    targetPid: targetPid,
    sourcePid: sourcePid
  )
}

func foregroundTransitionEvidence(
  _ resolution: ForegroundTransitionResolution
) -> [String: Any] {
  [
    "resolution": resolution.resolution,
    "systemFocusedPid": resolution.systemFocusedPid.map(Int.init) as Any,
    "workspaceFrontmostPid":
      resolution.workspaceFrontmostPid.map(Int.init) as Any,
    "disagreement": resolution.disagreement,
    "verifiedBy": resolution.verifiedBy,
  ]
}

func exactForegroundRecipientIsVerified(
  foregroundResolution: String,
  focusedWindowId: Int?,
  targetWindowId: Int
) -> Bool {
  foregroundResolution == "target" &&
    focusedWindowId == targetWindowId
}

func exactForegroundRecipient(
  target: NSRunningApplication,
  windowId: Int
) -> (ok: Bool, evidence: [String: Any]) {
  let workspace = NSWorkspace.shared.frontmostApplication
  let focused = accessibilityFocusedApplication()
  let foreground = resolveForegroundTransition(
    systemFocusedPid: focused?.processIdentifier,
    workspaceFrontmostPid: workspace?.processIdentifier,
    targetPid: target.processIdentifier,
    sourcePid: nil
  )
  let directFocusedWindow = focusedWindowElement(pid: target.processIdentifier)
  let focusedSummary = directFocusedWindow.map {
    windowSummary($0, pid: target.processIdentifier)
  }
  let focusedWindowId = number(focusedSummary?["windowId"]).map(Int.init)
  let ok = exactForegroundRecipientIsVerified(
    foregroundResolution: foreground.resolution,
    focusedWindowId: focusedWindowId,
    targetWindowId: windowId
  )
  var verifiedBy = foreground.verifiedBy
  verifiedBy.append("direct-application-focused-exact-window")
  return (
    ok,
    [
      "verified": ok,
      "targetPid": Int(target.processIdentifier),
      "targetBundleIdentifier": target.bundleIdentifier as Any,
      "targetWindowId": windowId,
      "workspaceFrontmostPid": workspace.map { Int($0.processIdentifier) } as Any,
      "systemFocusedPid": focused.map { Int($0.processIdentifier) } as Any,
      "systemFocusedWindowId": focusedWindowId as Any,
      "systemFocusedApplicationLookup": focused == nil ? "unavailable" : "available",
      "foregroundResolution": foreground.resolution,
      "foregroundDisagreement": foreground.disagreement,
      "verifiedBy": verifiedBy,
    ]
  )
}

struct ForegroundSourceLease {
  let processIdentifier: pid_t
  let processStartedAtMs: Int64
  let bundleIdentifier: String
  let windowId: Int?
  let geometry: [String: Double]?
  let element: AXUIElement?
  let identityKind: String
}

func stableSourceWindowCandidateIndex(
  summaries: [[String: Any]],
  focusedIndex: Int?
) -> Int? {
  guard let focusedIndex else {
    return nil
  }
  let stableIndices = summaries.indices.filter { index in
    let summary = summaries[index]
    guard summary["role"] as? String == kAXWindowRole as String,
      summary["subrole"] as? String == kAXStandardWindowSubrole as String,
      summary["minimized"] as? Bool != true,
      let position = summary["position"] as? [String: Double],
      position["x"]?.isFinite == true,
      position["y"]?.isFinite == true,
      let size = summary["size"] as? [String: Double],
      let width = size["width"],
      let height = size["height"],
      width.isFinite,
      height.isFinite,
      width > 0,
      height > 0 else {
      return false
    }
    return true
  }
  guard stableIndices.count == 1, stableIndices[0] == focusedIndex else {
    return nil
  }
  return focusedIndex
}

func uniqueStableSourceWindow(
  pid: pid_t,
  expectedElement: AXUIElement? = nil
) -> WindowSelection? {
  let windows = windowElements(pid: pid)
  guard !windows.isEmpty else {
    return nil
  }
  let focused = focusedWindowElement(pid: pid)
  let summaries = windows.map { window -> [String: Any] in
    var summary = windowSummary(window, pid: pid)
    summary["minimized"] = axBool(window, kAXMinimizedAttribute)
    return summary
  }
  let focusedIndex = windows.firstIndex(where: { sameAxElement(focused, $0) })
  guard let index = stableSourceWindowCandidateIndex(
    summaries: summaries,
    focusedIndex: focusedIndex
  ), expectedElement == nil || sameAxElement(expectedElement, windows[index]) else {
    return nil
  }
  return WindowSelection(
    element: windows[index],
    summary: summaries[index],
    source: "unique-focused-ax-standard-window",
    candidateCount: windows.count,
    transientCandidateCount: windows.count - 1
  )
}

func sourceLeaseIdentityMatches(
  expectedPid: pid_t,
  expectedBundleIdentifier: String,
  expectedWindowId: Int?,
  expectedGeometry: [String: Double]?,
  currentPid: pid_t,
  currentBundleIdentifier: String,
  currentWindowId: Int?,
  currentGeometry: [String: Double]?,
  axElementMatches: Bool,
  stableAxWindowUnique: Bool
) -> Bool {
  guard currentPid == expectedPid,
    currentBundleIdentifier == expectedBundleIdentifier else {
    return false
  }
  guard let expectedGeometry, let currentGeometry,
    coordinateRectsMatch(currentGeometry, expectedGeometry, tolerance: 0) else {
    return false
  }
  if let expectedWindowId {
    return currentWindowId == expectedWindowId
  }
  return axElementMatches && stableAxWindowUnique
}

func requestApplicationActivation(
  processIdentifier: pid_t,
  processStartedAtMs: Int64,
  bundleIdentifier: String
) -> [String: Any] {
  guard let app = liveRunningApplications().first(where: {
    $0.processIdentifier == processIdentifier &&
      $0.bundleIdentifier == bundleIdentifier &&
      mcpProcessStartedAtMs($0) == processStartedAtMs
  }) else {
    return [
      "ok": false,
      "status": "unavailable",
      "code": "activation-target-unavailable",
    ]
  }
  let workspaceRequested = app.activate(options: [.activateAllWindows])
  let accessibilityResult = AXUIElementSetAttributeValue(
    AXUIElementCreateApplication(processIdentifier),
    kAXFrontmostAttribute as CFString,
    kCFBooleanTrue
  )
  let accessibilityRequested = accessibilityResult == .success
  let requested = workspaceRequested || accessibilityRequested
  return [
    "ok": requested,
    "backend": "appkit-accessibility-exact-pid",
    "status": requested ? "requested" : "rejected",
    "code": requested
      ? "activation-exact-application-requested"
      : "activation-exact-application-rejected",
    "targetPid": Int(processIdentifier),
    "workspaceRequested": workspaceRequested,
    "accessibilityRequestCode": Int(accessibilityResult.rawValue),
  ]
}

let controlledBundleActivationScript = """
function run(argv) {
  if (argv.length !== 1 || !/^[A-Za-z0-9.-]{1,255}$/.test(argv[0])) {
    throw new Error("invalid bundle identifier");
  }
  Application(argv[0]).activate();
}
"""

struct JxaActivationCandidateFact {
  let processIdentifier: pid_t
  let processStartedAtMs: Int64
  let bundleIdentifier: String
  let regular: Bool
}

func jxaActivationCandidateIsUnique(
  _ candidates: [JxaActivationCandidateFact],
  processIdentifier: pid_t,
  processStartedAtMs: Int64,
  bundleIdentifier: String
) -> Bool {
  let matches = candidates.filter {
    $0.regular && $0.bundleIdentifier == bundleIdentifier
  }
  return matches.count == 1 &&
    matches[0].processIdentifier == processIdentifier &&
    matches[0].processStartedAtMs == processStartedAtMs
}

func activationProcessOutcome(
  timedOut: Bool,
  exited: Bool,
  exitedNormally: Bool,
  exitCode: Int32,
  permissionDenied: Bool
) -> [String: Any] {
  let succeeded = !timedOut && exited && exitedNormally && exitCode == 0
  return [
    "ok": succeeded,
    "status": timedOut
      ? "timeout"
      : permissionDenied
        ? "permission-denied"
        : succeeded
          ? "completed"
          : exitedNormally ? "failed" : "signaled",
    "code": timedOut
      ? "activation-jxa-timeout"
      : permissionDenied
        ? "activation-jxa-automation-permission-denied"
        : succeeded
          ? "activation-jxa-request-returned"
          : exitedNormally
            ? "activation-jxa-failed"
            : "activation-jxa-signaled",
    "exited": exited,
    "permissionClassification": permissionDenied ? "denied" : "not-detected",
  ]
}

func singleJxaActivationProofDeadlineMs(
  requestEndMs: Int,
  proofWindowMs: Int = 1_000,
  totalCapMs: Int = 2_200
) -> Int {
  min(max(0, totalCapMs), max(0, requestEndMs) + max(0, proofWindowMs))
}

func activationProofSampleIsInBounds(
  sampleMs: Int,
  proofDeadlineMs: Int
) -> Bool {
  sampleMs < proofDeadlineMs
}

func activationFailureDisposition(
  targetStillMatches: Bool,
  targetEverOwnedForeground: Bool,
  unexpectedForegroundObserved: Bool
) -> String {
  if !targetStillMatches {
    return "target-replaced"
  }
  if targetEverOwnedForeground || unexpectedForegroundObserved {
    return "reconciliation"
  }
  return "retry-safe"
}

func runBoundedJxaActivationProcess(
  executablePath: String,
  arguments: [String],
  deadline: Date
) -> [String: Any] {
  guard Date() < deadline else {
    return activationProcessOutcome(
      timedOut: true,
      exited: false,
      exitedNormally: false,
      exitCode: -1,
      permissionDenied: false
    )
  }
  let process = Process()
  process.executableURL = URL(fileURLWithPath: executablePath)
  process.arguments = arguments
  let stderr = Pipe()
  process.standardInput = FileHandle.nullDevice
  process.standardOutput = FileHandle.nullDevice
  process.standardError = stderr
  do {
    try process.run()
  } catch {
    return [
      "ok": false,
      "status": "unavailable",
      "code": "activation-jxa-process-unavailable",
      "exited": false,
      "permissionClassification": "not-checked",
    ]
  }
  while process.isRunning && Date() < deadline {
    usleep(10_000)
  }
  let timedOut = process.isRunning
  if process.isRunning && Date() < deadline {
    process.terminate()
    let terminateDeadline = min(deadline, Date().addingTimeInterval(0.1))
    while process.isRunning && Date() < terminateDeadline {
      usleep(5_000)
    }
  }
  if process.isRunning {
    kill(process.processIdentifier, SIGKILL)
    while process.isRunning && Date() < deadline {
      usleep(5_000)
    }
  }
  let exited = !process.isRunning
  guard exited else {
    try? stderr.fileHandleForReading.close()
    return activationProcessOutcome(
      timedOut: true,
      exited: false,
      exitedNormally: false,
      exitCode: -1,
      permissionDenied: false
    )
  }
  process.waitUntilExit()
  let errorText = trim(
    String(
      data: stderr.fileHandleForReading.readDataToEndOfFile(),
      encoding: .utf8
    ) ?? ""
  ).lowercased()
  let permissionDenied = [
    "not authorized",
    "not permitted",
    "automation",
    "(-1743)",
  ].contains(where: { errorText.contains($0) })
  return activationProcessOutcome(
    timedOut: timedOut,
    exited: true,
    exitedNormally: process.terminationReason == .exit,
    exitCode: process.terminationStatus,
    permissionDenied: permissionDenied
  )
}

func requestJxaBundleActivation(
  processIdentifier: pid_t,
  processStartedAtMs: Int64,
  bundleIdentifier: String,
  windowId: Int,
  expectedGeometry: [String: Double],
  deadline: Date
) -> [String: Any] {
  let base: [String: Any] = [
    "backend": "jxa-unique-bundle",
    "targetPid": Int(processIdentifier),
  ]
  guard Date() < deadline,
    bundleIdentifier.utf8.count <= 255,
    bundleIdentifier.range(
      of: #"^[A-Za-z0-9.-]{1,255}$"#,
      options: .regularExpression
    ) != nil else {
    return base.merging([
      "ok": false,
      "status": "skipped",
      "code": "activation-jxa-invalid-request",
      "permissionClassification": "not-checked",
    ]) { _, new in new }
  }
  let runningApps = liveRunningApplications()
  let bundleCandidates = runningApps.compactMap {
    candidate -> JxaActivationCandidateFact? in
    guard let candidateBundleIdentifier = candidate.bundleIdentifier,
      let candidateStartedAtMs = mcpProcessStartedAtMs(candidate) else {
      return nil
    }
    return JxaActivationCandidateFact(
      processIdentifier: candidate.processIdentifier,
      processStartedAtMs: candidateStartedAtMs,
      bundleIdentifier: candidateBundleIdentifier,
      regular: candidate.activationPolicy == .regular
    )
  }
  guard jxaActivationCandidateIsUnique(
    bundleCandidates,
    processIdentifier: processIdentifier,
    processStartedAtMs: processStartedAtMs,
    bundleIdentifier: bundleIdentifier
  ) else {
    return base.merging([
      "ok": false,
      "status": "ambiguous",
      "code": "activation-jxa-bundle-ambiguous",
      "permissionClassification": "not-checked",
    ]) { _, new in new }
  }
  guard let app = runningApps.first(where: {
      $0.processIdentifier == processIdentifier &&
        $0.bundleIdentifier == bundleIdentifier
    }),
    mcpProcessStartedAtMs(app) == processStartedAtMs,
    let selection = preferredWindow(
      pid: processIdentifier,
      explicitWindowId: windowId
    ),
    number(selection.summary["windowId"]).map(Int.init) == windowId,
    selection.summary["minimized"] as? Bool != true,
    let geometry = axRect(selection.element),
    coordinateRectsMatch(geometry, expectedGeometry, tolerance: 0) else {
    return base.merging([
      "ok": false,
      "status": "skipped",
      "code": "activation-jxa-target-changed",
      "permissionClassification": "not-checked",
    ]) { _, new in new }
  }

  return base.merging(runBoundedJxaActivationProcess(
    executablePath: "/usr/bin/osascript",
    arguments: [
      "-l", "JavaScript", "-e", controlledBundleActivationScript, "--",
      bundleIdentifier,
    ],
    deadline: deadline
  )) { _, new in new }
}

func runBoundedActivationProcess(
  executablePath: String,
  arguments: [String],
  deadline: Date
) -> [String: Any] {
  guard Date() < deadline else {
    return [
      "ok": false,
      "status": "timeout",
      "code": "activation-process-timeout",
      "exited": false,
    ]
  }
  let process = Process()
  process.executableURL = URL(fileURLWithPath: executablePath)
  process.arguments = arguments
  process.standardInput = FileHandle.nullDevice
  process.standardOutput = FileHandle.nullDevice
  process.standardError = FileHandle.nullDevice
  do {
    try process.run()
  } catch {
    return [
      "ok": false,
      "status": "unavailable",
      "code": "activation-process-unavailable",
      "message": "\(error)",
    ]
  }
  while process.isRunning && Date() < deadline {
    usleep(10_000)
  }
  let timedOut = process.isRunning
  if process.isRunning && Date() < deadline {
    process.terminate()
    let terminateDeadline = min(deadline, Date().addingTimeInterval(0.1))
    while process.isRunning && Date() < terminateDeadline {
      usleep(5_000)
    }
  }
  if process.isRunning {
    kill(process.processIdentifier, SIGKILL)
    while process.isRunning && Date() < deadline {
      usleep(5_000)
    }
  }
  let exited = !process.isRunning
  if exited {
    process.waitUntilExit()
  }
  let succeeded = !timedOut && exited &&
    process.terminationReason == .exit &&
    process.terminationStatus == 0
  return [
    "ok": succeeded,
    "status": timedOut ? "timeout" : succeeded ? "completed" : "failed",
    "code": timedOut
      ? "activation-process-timeout"
      : succeeded
        ? "activation-process-completed"
        : "activation-process-failed",
    "exited": exited,
  ]
}

func requestSystemEventsActivation(
  processIdentifier: pid_t,
  processStartedAtMs: Int64,
  bundleIdentifier: String,
  deadline: Date? = nil
) -> [String: Any] {
  guard liveRunningApplications().contains(where: {
    $0.processIdentifier == processIdentifier &&
      $0.bundleIdentifier == bundleIdentifier &&
      mcpProcessStartedAtMs($0) == processStartedAtMs
  }) else {
    return [
      "ok": false,
      "status": "unavailable",
      "code": "activation-target-identity-stale",
      "targetPid": Int(processIdentifier),
      "backend": "system-events-exact-pid",
    ]
  }
  let focusScript = """
  on run argv
    if (count of argv) is not 1 then error "invalid pid"
    set targetPid to (item 1 of argv) as integer
    tell application "System Events"
      set frontmost of first process whose unix id is targetPid to true
    end tell
  end run
  """
  var result = runBoundedActivationProcess(
    executablePath: "/usr/bin/osascript",
    arguments: ["-e", focusScript, "--", "\(processIdentifier)"],
    deadline: deadline ?? Date().addingTimeInterval(0.6)
  )
  result["targetPid"] = Int(processIdentifier)
  result["backend"] = "system-events-exact-pid"
  result["permissionClassification"] = "unavailable"
  return result
}

func foregroundSourceLease() -> ForegroundSourceLease? {
  let systemFocused = accessibilityFocusedApplication()
  guard let app = NSWorkspace.shared.frontmostApplication,
    app.activationPolicy == .regular,
    let bundleIdentifier = app.bundleIdentifier,
    let processStartedAtMs = mcpProcessStartedAtMs(app),
    systemFocused == nil || systemFocused?.processIdentifier == app.processIdentifier else {
    return nil
  }
  guard let window = focusedWindowElement(pid: app.processIdentifier),
    let geometry = axRect(window) else {
    return ForegroundSourceLease(
      processIdentifier: app.processIdentifier,
      processStartedAtMs: processStartedAtMs,
      bundleIdentifier: bundleIdentifier,
      windowId: nil,
      geometry: nil,
      element: nil,
      identityKind: "application"
    )
  }
  let summary = windowSummary(window, pid: app.processIdentifier)
  let windowId = number(summary["windowId"]).map(Int.init)
  if windowId == nil {
    guard let unique = uniqueStableSourceWindow(
      pid: app.processIdentifier,
      expectedElement: window
    ), sameAxElement(unique.element, window) else {
      return ForegroundSourceLease(
        processIdentifier: app.processIdentifier,
        processStartedAtMs: processStartedAtMs,
        bundleIdentifier: bundleIdentifier,
        windowId: nil,
        geometry: nil,
        element: nil,
        identityKind: "application"
      )
    }
  }
  return ForegroundSourceLease(
    processIdentifier: app.processIdentifier,
    processStartedAtMs: processStartedAtMs,
    bundleIdentifier: bundleIdentifier,
    windowId: windowId,
    geometry: geometry,
    element: window,
    identityKind: windowId == nil
      ? "unique-ax-standard-window"
      : "exact-window-id"
  )
}

func foregroundSourceApplicationMatches(_ expected: ForegroundSourceLease) -> Bool {
  let foreground = currentForegroundTransition(
    targetPid: expected.processIdentifier,
    sourcePid: nil
  )
  guard foreground.resolution == "target",
    let app = liveRunningApplications().first(where: {
      $0.processIdentifier == expected.processIdentifier &&
        $0.bundleIdentifier == expected.bundleIdentifier &&
        mcpProcessStartedAtMs($0) == expected.processStartedAtMs
    }) else {
    return false
  }
  return app.bundleIdentifier == expected.bundleIdentifier
}

func foregroundSourceLeaseMatches(_ expected: ForegroundSourceLease) -> Bool {
  guard expected.identityKind != "application",
    let expectedElement = expected.element else {
    return false
  }
  let foreground = currentForegroundTransition(
    targetPid: expected.processIdentifier,
    sourcePid: nil
  )
  guard foreground.resolution == "target",
    let app = liveRunningApplications().first(where: {
      $0.processIdentifier == expected.processIdentifier &&
        $0.bundleIdentifier == expected.bundleIdentifier &&
        mcpProcessStartedAtMs($0) == expected.processStartedAtMs
    }),
    app.activationPolicy == .regular,
    let bundleIdentifier = app.bundleIdentifier,
    let focused = focusedWindowElement(pid: app.processIdentifier),
    let geometry = axRect(focused) else {
    return false
  }
  let summary = windowSummary(focused, pid: app.processIdentifier)
  let currentWindowId = number(summary["windowId"]).map(Int.init)
  let axElementMatches = sameAxElement(expectedElement, focused)
  let stableAxWindowUnique: Bool
  if expected.windowId == nil {
    stableAxWindowUnique = uniqueStableSourceWindow(
      pid: expected.processIdentifier,
      expectedElement: expectedElement
    ) != nil
  } else {
    stableAxWindowUnique = false
  }
  return sourceLeaseIdentityMatches(
    expectedPid: expected.processIdentifier,
    expectedBundleIdentifier: expected.bundleIdentifier,
    expectedWindowId: expected.windowId,
    expectedGeometry: expected.geometry,
    currentPid: app.processIdentifier,
    currentBundleIdentifier: bundleIdentifier,
    currentWindowId: currentWindowId,
    currentGeometry: geometry,
    axElementMatches: axElementMatches,
    stableAxWindowUnique: stableAxWindowUnique
  )
}

func activateExactWindowForBoundAction(
  targetPid: pid_t,
  targetProcessStartedAtMs: Int64,
  sourcePid: pid_t?,
  bundleIdentifier: String,
  windowId: Int,
  expectedGeometry: [String: Double],
  coordinateActionPoint: CGPoint?,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> (ok: Bool, evidence: [String: Any]) {
  guard AXIsProcessTrusted() else {
    return (
      false,
      [
        "verified": false,
        "retrySafe": true,
        "status": "rejected",
        "code": "foreground-lease-accessibility-unavailable",
        "message": "Accessibility trust is required before acquiring a foreground lease.",
      ]
    )
  }
  guard let target = liveRunningApplications().first(where: {
      $0.processIdentifier == targetPid &&
        $0.bundleIdentifier == bundleIdentifier
    }),
    mcpProcessStartedAtMs(target) == targetProcessStartedAtMs,
    let selection = preferredWindow(pid: targetPid, explicitWindowId: windowId),
    number(selection.summary["windowId"]).map(Int.init) == windowId,
    selection.summary["minimized"] as? Bool != true,
    let geometry = axRect(selection.element),
    coordinateRectsMatch(geometry, expectedGeometry, tolerance: 0) else {
    return (
      false,
      [
        "verified": false,
        "retrySafe": true,
        "status": "rejected",
        "code": "foreground-lease-target-mismatch",
        "message": "The bound exact application/window identity or geometry changed before activation.",
      ]
    )
  }

  func visibilityProof() -> (ok: Bool, evidence: [String: Any]) {
    if let coordinateActionPoint {
      return exactWindowActionRegionVisibility(
        targetPid: targetPid,
        windowId: windowId,
        bounds: geometry,
        point: coordinateActionPoint,
        trustedOverlayPid: trustedOverlayPid,
        trustedOverlayWindowId: trustedOverlayWindowId
      )
    }
    return exactWindowVisibility(
      targetPid: targetPid,
      windowId: windowId,
      bounds: geometry,
      trustedOverlayPid: trustedOverlayPid,
      trustedOverlayWindowId: trustedOverlayWindowId
    )
  }

  let alreadyForeground = exactForegroundRecipient(target: target, windowId: windowId)
  let alreadyVisible = visibilityProof()
  if alreadyForeground.ok && alreadyVisible.ok {
    return (
      true,
      [
        "verified": true,
        "activated": false,
        "recipient": alreadyForeground.evidence,
        "visibility": alreadyVisible.evidence,
      ]
    )
  }
  let activationStartedAtNs = monotonicNanoseconds()
  func elapsedMs() -> Int {
    let now = monotonicNanoseconds()
    guard activationStartedAtNs > 0, now >= activationStartedAtNs else {
      return 0
    }
    return Int((now - activationStartedAtNs) / 1_000_000)
  }
  let requestStartMs = elapsedMs()
  var jxaRequest = requestJxaBundleActivation(
    processIdentifier: targetPid,
    processStartedAtMs: targetProcessStartedAtMs,
    bundleIdentifier: bundleIdentifier,
    windowId: windowId,
    expectedGeometry: expectedGeometry,
    deadline: Date().addingTimeInterval(1)
  )
  let requestEndMs = elapsedMs()
  jxaRequest["requestStartMs"] = requestStartMs
  jxaRequest["requestEndMs"] = requestEndMs
  let request: [String: Any] = ["jxa": jxaRequest]
  var targetStillMatches = true
  var targetProof = exactForegroundRecipient(target: target, windowId: windowId)
  var visibility = visibilityProof()
  var targetOwnsForeground = false
  var targetEverOwnedForeground = false
  var unexpectedForegroundObserved = false
  var firstTargetObservedMs: Int?
  var latestForeground = currentForegroundTransition(
    targetPid: targetPid,
    sourcePid: sourcePid
  )
  func timingEvidence() -> [String: Any] {
    [
      "requestTimeoutMs": 1_000,
      "proofWindowMs": 1_000,
      "totalCapMs": 2_200,
      "firstTargetObservedMs": firstTargetObservedMs as Any,
      "completedMs": elapsedMs(),
    ]
  }
  func proveExactTarget(untilElapsedMs deadlineMs: Int) -> [String: Any]? {
    while activationProofSampleIsInBounds(
      sampleMs: elapsedMs(),
      proofDeadlineMs: deadlineMs
    ) {
      guard let freshTarget = liveRunningApplications().first(where: {
          $0.processIdentifier == targetPid &&
            $0.bundleIdentifier == bundleIdentifier
        }),
        mcpProcessStartedAtMs(freshTarget) == targetProcessStartedAtMs,
        let freshSelection = preferredWindow(pid: targetPid, explicitWindowId: windowId),
        number(freshSelection.summary["windowId"]).map(Int.init) == windowId,
        freshSelection.summary["minimized"] as? Bool != true,
        let freshGeometry = axRect(freshSelection.element),
        coordinateRectsMatch(freshGeometry, expectedGeometry, tolerance: 0)
      else {
        targetStillMatches = false
        return nil
      }
      latestForeground = currentForegroundTransition(
        targetPid: targetPid,
        sourcePid: sourcePid
      )
      targetOwnsForeground = latestForeground.resolution == "target"
      if targetOwnsForeground && firstTargetObservedMs == nil {
        firstTargetObservedMs = elapsedMs()
      }
      targetEverOwnedForeground =
        targetEverOwnedForeground || targetOwnsForeground
      if latestForeground.resolution == "unexpected" {
        unexpectedForegroundObserved = true
        return nil
      }
      if targetOwnsForeground {
        _ = AXUIElementPerformAction(
          freshSelection.element,
          kAXRaiseAction as CFString
        )
        targetProof = exactForegroundRecipient(
          target: freshTarget,
          windowId: windowId
        )
        visibility = visibilityProof()
        if targetProof.ok && visibility.ok &&
          activationProofSampleIsInBounds(
            sampleMs: elapsedMs(),
            proofDeadlineMs: deadlineMs
          ) {
          return [
            "verified": true,
            "activated": true,
            "request": request,
            "targetEverOwnedForeground": targetEverOwnedForeground,
            "timing": timingEvidence(),
            "foreground": foregroundTransitionEvidence(latestForeground),
            "recipient": targetProof.evidence,
            "visibility": visibility.evidence,
          ]
        }
      }
      usleep(20_000)
    }
    return nil
  }
  let proofDeadlineMs = singleJxaActivationProofDeadlineMs(
    requestEndMs: requestEndMs
  )
  if let evidence = proveExactTarget(untilElapsedMs: proofDeadlineMs) {
    return (true, evidence)
  }
  let timing = timingEvidence()
  let failureDisposition = activationFailureDisposition(
    targetStillMatches: targetStillMatches,
    targetEverOwnedForeground: targetEverOwnedForeground,
    unexpectedForegroundObserved: unexpectedForegroundObserved
  )
  if failureDisposition == "retry-safe" {
    return (
      false,
      [
        "verified": false,
        "activated": false,
        "retrySafe": true,
        "status": "rejected",
        "code": "activation-target-not-foreground",
        "message": "The exact target did not acquire foreground; no target dispatch occurred.",
        "request": request,
        "targetEverOwnedForeground": targetEverOwnedForeground,
        "timing": timing,
        "foreground": foregroundTransitionEvidence(latestForeground),
      ]
    )
  }
  return (
    false,
    [
      "verified": false,
      "activated": targetEverOwnedForeground,
      "retrySafe": false,
      "reconciliationRequired": true,
      "status": "reconciliation-required",
      "code": failureDisposition == "target-replaced"
        ? "activation-target-replaced"
        : "activation-reconciliation-required",
      "message": "Activation did not produce an authoritative safe outcome; do not retry automatically.",
      "request": request,
      "targetEverOwnedForeground": targetEverOwnedForeground,
      "unexpectedForegroundObserved": unexpectedForegroundObserved,
      "timing": timing,
      "foreground": foregroundTransitionEvidence(latestForeground),
      "recipient": targetProof.evidence,
      "visibility": visibility.evidence,
    ]
  )
}

func resolveForegroundSourceWindow(
  _ source: ForegroundSourceLease
) -> WindowSelection? {
  guard foregroundSourceProcessMatches(source) else {
    return nil
  }
  if let windowId = source.windowId {
    guard let selection = preferredWindow(
      pid: source.processIdentifier,
      explicitWindowId: windowId
    ), number(selection.summary["windowId"]).map(Int.init) == windowId else {
      return nil
    }
    return selection
  }
  guard let element = source.element else {
    return nil
  }
  return uniqueStableSourceWindow(
    pid: source.processIdentifier,
    expectedElement: element
  )
}

func foregroundSourceProcessMatches(_ source: ForegroundSourceLease) -> Bool {
  liveRunningApplications().contains {
    $0.processIdentifier == source.processIdentifier &&
      $0.bundleIdentifier == source.bundleIdentifier &&
      mcpProcessStartedAtMs($0) == source.processStartedAtMs
  }
}

func restoreSourceAfterBoundAction(
  original: ForegroundSourceLease?,
  targetPid: pid_t,
  targetWindowId: Int,
  requireExactTargetWindow: Bool = true
) -> [String: Any] {
  guard let original = original else {
    return ["status": "skipped", "reason": "source-window-lease-unavailable"]
  }
  guard foregroundSourceProcessMatches(original) else {
    return [
      "status": "skipped",
      "restored": false,
      "reason": "source-process-identity-stale",
      "sourceIdentityKind": original.identityKind,
    ]
  }
  if original.processIdentifier == targetPid &&
      original.windowId == targetWindowId {
    return ["status": "skipped", "reason": "target-was-original-foreground"]
  }
  let sourceAlreadyRestored = original.identityKind == "application"
    ? foregroundSourceApplicationMatches(original)
    : foregroundSourceLeaseMatches(original)
  if sourceAlreadyRestored {
    return [
      "status": "completed",
      "restored": true,
      "reason": "source-already-restored",
      "sourcePid": Int(original.processIdentifier),
      "sourceIdentityKind": original.identityKind,
      "restorationStrength": original.identityKind == "application"
        ? "application"
        : original.windowId == nil
          ? "unique-ax-window"
          : "exact-window-id",
    ]
  }
  guard let target = liveRunningApplications().first(where: {
    $0.processIdentifier == targetPid
  }) else {
    return ["status": "skipped", "reason": "foreground-changed-before-restore"]
  }
  func targetStillOwnsForeground() -> Bool {
    requireExactTargetWindow
      ? exactForegroundRecipient(target: target, windowId: targetWindowId).ok
      : partialForegroundRecipient(targetPid: targetPid)
  }
  guard targetStillOwnsForeground() else {
    return ["status": "skipped", "reason": "foreground-changed-before-restore"]
  }
  guard let app = liveRunningApplications().first(where: {
    $0.processIdentifier == original.processIdentifier &&
      $0.bundleIdentifier == original.bundleIdentifier &&
      mcpProcessStartedAtMs($0) == original.processStartedAtMs
  }) else {
    return [
      "status": "skipped",
      "restored": false,
      "reason": "source-application-unavailable",
      "sourceIdentityKind": original.identityKind,
    ]
  }
  if original.identityKind == "application" {
    guard targetStillOwnsForeground() else {
      return ["status": "skipped", "reason": "foreground-changed-before-restore"]
    }
    let deadline = Date().addingTimeInterval(1)
    var request: [String: Any] = [
      "primary": requestApplicationActivation(
        processIdentifier: original.processIdentifier,
        processStartedAtMs: original.processStartedAtMs,
        bundleIdentifier: original.bundleIdentifier
      ),
    ]
    var restored = foregroundSourceApplicationMatches(original)
    let primaryDeadline = min(deadline, Date().addingTimeInterval(0.25))
    while !restored && Date() < primaryDeadline {
      usleep(20_000)
      restored = foregroundSourceApplicationMatches(original)
    }
    if !restored {
      guard targetStillOwnsForeground() else {
        return [
          "status": "skipped",
          "restored": false,
          "reason": "foreground-changed-before-restore",
          "sourcePid": Int(app.processIdentifier),
          "sourceIdentityKind": original.identityKind,
        ]
      }
      guard foregroundSourceProcessMatches(original) else {
        return [
          "status": "skipped",
          "restored": false,
          "reason": "source-process-identity-stale",
          "sourceIdentityKind": original.identityKind,
        ]
      }
      request["fallback"] = requestSystemEventsActivation(
        processIdentifier: original.processIdentifier,
        processStartedAtMs: original.processStartedAtMs,
        bundleIdentifier: original.bundleIdentifier
      )
      while !restored && Date() < deadline {
        usleep(20_000)
        restored = foregroundSourceApplicationMatches(original)
      }
    }
    return [
      "status": restored ? "completed" : "failed",
      "restored": restored,
      "reason": restored
        ? "source-application-restored"
        : "source-application-restore-unconfirmed",
      "request": request,
      "sourcePid": Int(app.processIdentifier),
      "sourceIdentityKind": original.identityKind,
      "restorationStrength": "application",
    ]
  }
  guard let expectedGeometry = original.geometry,
    let selection = resolveForegroundSourceWindow(original),
    selection.summary["minimized"] as? Bool != true,
    let geometry = axRect(selection.element),
    coordinateRectsMatch(geometry, expectedGeometry, tolerance: 0)
  else {
    return [
      "status": "skipped",
      "restored": false,
      "reason": "source-window-lease-changed-before-restore",
      "sourceIdentityKind": original.identityKind,
    ]
  }
  guard targetStillOwnsForeground() else {
    return ["status": "skipped", "reason": "foreground-changed-before-restore"]
  }
  let deadline = Date().addingTimeInterval(1)
  var request: [String: Any] = [
    "primary": requestApplicationActivation(
      processIdentifier: original.processIdentifier,
      processStartedAtMs: original.processStartedAtMs,
      bundleIdentifier: original.bundleIdentifier
    ),
  ]
  var restored = false
  func confirmExactSource(until confirmationDeadline: Date) {
    while !restored && Date() < confirmationDeadline {
      if currentForegroundTransition(
          targetPid: original.processIdentifier,
          sourcePid: targetPid
        ).resolution == "target",
        let freshSelection = resolveForegroundSourceWindow(original) {
        _ = AXUIElementPerformAction(
          freshSelection.element,
          kAXRaiseAction as CFString
        )
        restored = foregroundSourceLeaseMatches(original)
      }
      if !restored {
        usleep(20_000)
      }
    }
  }
  confirmExactSource(
    until: min(deadline, Date().addingTimeInterval(0.25))
  )
  if !restored {
    guard targetStillOwnsForeground() else {
      return [
        "status": "skipped",
        "restored": false,
        "reason": "foreground-changed-before-restore",
        "sourcePid": Int(app.processIdentifier),
        "sourceIdentityKind": original.identityKind,
      ]
    }
    guard foregroundSourceProcessMatches(original) else {
      return [
        "status": "skipped",
        "restored": false,
        "reason": "source-process-identity-stale",
        "sourceIdentityKind": original.identityKind,
      ]
    }
    request["fallback"] = requestSystemEventsActivation(
      processIdentifier: original.processIdentifier,
      processStartedAtMs: original.processStartedAtMs,
      bundleIdentifier: original.bundleIdentifier
    )
    confirmExactSource(until: deadline)
  }
  return [
    "status": restored ? "completed" : "failed",
    "restored": restored,
    "reason": restored
      ? "source-window-lease-restored"
      : "source-window-lease-restore-unconfirmed",
    "request": request,
    "sourcePid": Int(app.processIdentifier),
    "sourceIdentityKind": original.identityKind,
    "restorationStrength": original.windowId == nil
      ? "unique-ax-window"
      : "exact-window-id",
  ]
}

func partialForegroundRecipient(targetPid: pid_t) -> Bool {
  currentForegroundTransition(
    targetPid: targetPid,
    sourcePid: nil
  ).resolution == "target" &&
    focusedWindowElement(pid: targetPid) != nil
}

func exactWindowPointVisibility(
  targetPid: pid_t,
  windowId: Int,
  point: CGPoint,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> (ok: Bool, evidence: [String: Any]) {
  guard let windows = CGWindowListCopyWindowInfo(
    [.optionOnScreenOnly, .excludeDesktopElements],
    kCGNullWindowID
  ) as? [[String: Any]] else {
    return (
      false,
      [
        "verified": false,
        "source": "window-server-z-order",
        "reason": "WindowServer on-screen ordering was unavailable.",
      ]
    )
  }
  return exactWindowPointVisibilityProof(
    targetPid: targetPid,
    windowId: windowId,
    point: point,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId,
    windows: windows
  )
}

func exactWindowPointVisibilityProof(
  targetPid: pid_t,
  windowId: Int,
  point: CGPoint,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?,
  windows: [[String: Any]]
) -> (ok: Bool, evidence: [String: Any]) {
  var topmostCoveringWindow: [String: Any]?
  var ignoredSystemCursorSurfaceCount = 0
  for window in windows {
    let ownerPid = pid_t(number(window[kCGWindowOwnerPID as String]) ?? -1)
    let candidateWindowId = number(window[kCGWindowNumber as String]).map(Int.init)
    if let trustedOverlayPid = trustedOverlayPid,
      let trustedOverlayWindowId = trustedOverlayWindowId,
      ownerPid == trustedOverlayPid,
      candidateWindowId == trustedOverlayWindowId {
      continue
    }
    if isNonOccludingSystemCursorSurface(window) {
      ignoredSystemCursorSurfaceCount += 1
      continue
    }
    let alpha = number(window[kCGWindowAlpha as String]) ?? 1
    guard alpha > 0,
      let bounds = window[kCGWindowBounds as String] as? [String: Any],
      let x = number(bounds["X"]),
      let y = number(bounds["Y"]),
      let width = number(bounds["Width"]),
      let height = number(bounds["Height"]),
      width > 0,
      height > 0,
      CGRect(x: x, y: y, width: width, height: height).contains(point)
    else {
      continue
    }
    topmostCoveringWindow = window
    break
  }
  let coveringWindowId = topmostCoveringWindow
    .flatMap { number($0[kCGWindowNumber as String]) }
    .map(Int.init)
  let coveringPid = topmostCoveringWindow
    .flatMap { number($0[kCGWindowOwnerPID as String]) }
    .map(Int.init)
  let verified = coveringWindowId == windowId &&
    coveringPid == Int(targetPid)
  return (
    verified,
    [
      "verified": verified,
      "source": "window-server-z-order",
      "targetPid": Int(targetPid),
      "targetWindowId": windowId,
      "point": ["x": point.x, "y": point.y],
      "topmostCoveringPid": coveringPid as Any,
      "topmostCoveringWindowId": coveringWindowId as Any,
      "trustedOverlayPid": trustedOverlayPid.map(Int.init) as Any,
      "trustedOverlayWindowId": trustedOverlayWindowId as Any,
      "ignoredSystemCursorSurfaceCount": ignoredSystemCursorSurfaceCount,
      "verifiedBy": [
        "window-server-onscreen-order",
        "topmost-point-coverage",
        "strict-system-cursor-surface-exclusion",
      ],
    ]
  )
}

func exactForegroundCoordinateRecipient(
  target: NSRunningApplication,
  windowId: Int,
  point: CGPoint,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> (ok: Bool, evidence: [String: Any]) {
  let foreground = exactForegroundRecipient(
    target: target,
    windowId: windowId
  )
  let visibility = exactWindowPointVisibility(
    targetPid: target.processIdentifier,
    windowId: windowId,
    point: point,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  var evidence = foreground.evidence
  evidence["verified"] = foreground.ok && visibility.ok
  evidence["visibility"] = visibility.evidence
  return (foreground.ok && visibility.ok, evidence)
}

func keyCode(_ key: String) -> CGKeyCode? {
  let keys: [String: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7,
    "c": 8, "v": 9, "b": 11, "q": 12, "w": 13, "e": 14, "r": 15,
    "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21, "6": 22,
    "5": 23, "=": 24, "9": 25, "7": 26, "-": 27, "8": 28, "0": 29,
    "]": 30, "o": 31, "u": 32, "[": 33, "i": 34, "p": 35, "return": 36,
    "enter": 36, "l": 37, "j": 38, "'": 39, "k": 40, ";": 41, "\\": 42,
    ",": 43, "/": 44, "n": 45, "m": 46, ".": 47, "tab": 48, "space": 49,
    "`": 50, "delete": 51, "escape": 53, "left": 123, "right": 124,
    "down": 125, "up": 126,
  ]
  return keys[key.lowercased()]
}

func eventFlags(_ modifiers: [String]) -> CGEventFlags {
  var flags: CGEventFlags = []
  for modifier in modifiers.map({ $0.lowercased() }) {
    if ["cmd", "command", "meta"].contains(modifier) { flags.insert(.maskCommand) }
    if modifier == "shift" { flags.insert(.maskShift) }
    if ["option", "alt"].contains(modifier) { flags.insert(.maskAlternate) }
    if ["control", "ctrl"].contains(modifier) { flags.insert(.maskControl) }
  }
  return flags
}

func canonicalKeyboardModifiers(_ modifiers: [String]) -> [String]? {
  var result: [String] = []
  for raw in modifiers {
    let modifier = raw.lowercased()
    let canonical: String
    if ["cmd", "command", "meta"].contains(modifier) {
      canonical = "command"
    } else if modifier == "shift" {
      canonical = "shift"
    } else if ["option", "alt"].contains(modifier) {
      canonical = "option"
    } else if ["control", "ctrl"].contains(modifier) {
      canonical = "control"
    } else {
      return nil
    }
    if !result.contains(canonical) {
      result.append(canonical)
    }
  }
  return result
}

func modifierKeyCode(_ modifier: String) -> CGKeyCode? {
  [
    "command": 55,
    "shift": 56,
    "option": 58,
    "control": 59,
  ][modifier]
}

func isNonOccludingSystemCursorSurface(_ window: [String: Any]) -> Bool {
  guard
    (window[kCGWindowOwnerName as String] as? String) == "Window Server",
    (window[kCGWindowName as String] as? String) == "Cursor",
    number(window[kCGWindowLayer as String]).map(Int.init)
      == Int(CGWindowLevelForKey(.cursorWindow)),
    (window[kCGWindowIsOnscreen as String] as? NSNumber)?.boolValue == true,
    number(window[kCGWindowSharingState as String]).map(Int.init)
      == Int(CGWindowSharingType.readOnly.rawValue),
    number(window[kCGWindowStoreType as String]).map(Int.init)
      == Int(CGWindowBackingType.backingStoreBuffered.rawValue),
    let rawBounds = window[kCGWindowBounds as String] as? [String: Any],
    let width = number(rawBounds["Width"]),
    let height = number(rawBounds["Height"]),
    width > 0,
    height > 0,
    width <= 512,
    height <= 512
  else {
    return false
  }
  return true
}

func exactWindowOcclusionProof(
  targetPid: pid_t,
  windowId: Int,
  bounds: [String: Double],
  actionRegion: CGRect?,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?,
  windows: [[String: Any]],
  screenFrames: [CGRect]
) -> (ok: Bool, evidence: [String: Any]) {
  guard let x = bounds["x"],
    let y = bounds["y"],
    let width = bounds["width"],
    let height = bounds["height"],
    width > 2,
    height > 2 else {
    return (
      false,
      [
        "verified": false,
        "source": "window-server-z-order",
        "reason": "Exact positive target-window geometry is required.",
      ]
    )
  }
  let targetBounds = CGRect(x: x, y: y, width: width, height: height)
  let proofRegion = actionRegion.map { $0.intersection(targetBounds) } ?? targetBounds
  guard !proofRegion.isNull,
    !proofRegion.isInfinite,
    proofRegion.width > 0,
    proofRegion.height > 0 else {
    return (
      false,
      [
        "verified": false,
        "source": "window-server-z-order",
        "reason": "The action visibility region must be positive and contained by the exact target window.",
        "targetBounds": [
          "x": targetBounds.minX,
          "y": targetBounds.minY,
          "width": targetBounds.width,
          "height": targetBounds.height,
        ],
        "actionRegion": [
          "x": proofRegion.minX,
          "y": proofRegion.minY,
          "width": proofRegion.width,
          "height": proofRegion.height,
        ],
      ]
    )
  }
  guard screenFrames.contains(where: { $0.contains(targetBounds) }) else {
    return (
      false,
      [
        "verified": false,
        "source": "window-server-z-order",
        "reason": "The exact target window is not fully contained by one display.",
      ]
    )
  }
  var blockers: [[String: Any]] = []
  var ignoredSystemCursorSurfaceCount = 0
  var nonOverlappingSurfaceCount = 0
  var foundTarget = false
  for window in windows {
    let ownerPid = Int(number(window[kCGWindowOwnerPID as String]) ?? -1)
    let candidateWindowId = number(window[kCGWindowNumber as String]).map(Int.init)
    if ownerPid == Int(targetPid), candidateWindowId == windowId {
      foundTarget = true
      break
    }
    if let trustedOverlayPid = trustedOverlayPid,
      let trustedOverlayWindowId = trustedOverlayWindowId,
      ownerPid == Int(trustedOverlayPid),
      candidateWindowId == trustedOverlayWindowId {
      continue
    }
    if isNonOccludingSystemCursorSurface(window) {
      ignoredSystemCursorSurfaceCount += 1
      continue
    }
    let alpha = number(window[kCGWindowAlpha as String]) ?? 1
    guard alpha > 0,
      let rawBounds = window[kCGWindowBounds as String] as? [String: Any],
      let blockerX = number(rawBounds["X"]),
      let blockerY = number(rawBounds["Y"]),
      let blockerWidth = number(rawBounds["Width"]),
      let blockerHeight = number(rawBounds["Height"]),
      blockerWidth > 0,
      blockerHeight > 0 else {
      continue
    }
    let blockerBounds = CGRect(
        x: blockerX,
        y: blockerY,
        width: blockerWidth,
        height: blockerHeight
      )
    guard blockerBounds.intersects(proofRegion) else {
      nonOverlappingSurfaceCount += 1
      continue
    }
    blockers.append([
      "ownerPid": ownerPid,
      "windowId": candidateWindowId as Any,
      "ownerName": window[kCGWindowOwnerName as String] as Any,
      "bounds": [
        "x": blockerBounds.minX,
        "y": blockerBounds.minY,
        "width": blockerBounds.width,
        "height": blockerBounds.height,
      ],
    ])
  }
  let verified = foundTarget && blockers.isEmpty
  let proofKind = actionRegion == nil
    ? "full-target-bounds"
    : "coordinate-action-region"
  return (
    verified,
    [
      "verified": verified,
      "source": "window-server-z-order",
      "targetPid": Int(targetPid),
      "targetWindowId": windowId,
      "targetFound": foundTarget,
      "proofKind": proofKind,
      "targetBounds": [
        "x": targetBounds.minX,
        "y": targetBounds.minY,
        "width": targetBounds.width,
        "height": targetBounds.height,
      ],
      "actionRegion": [
        "x": proofRegion.minX,
        "y": proofRegion.minY,
        "width": proofRegion.width,
        "height": proofRegion.height,
      ],
      "blockerCount": blockers.count,
      "blockers": Array(blockers.prefix(4)),
      "nonOverlappingSurfaceCount": nonOverlappingSurfaceCount,
      "ignoredSystemCursorSurfaceCount": ignoredSystemCursorSurfaceCount,
      "verifiedBy": [
        "window-server-onscreen-order",
        actionRegion == nil
          ? "full-target-bounds-occlusion-scan"
          : "coordinate-action-region-occlusion-scan",
        "single-display-containment",
      ],
    ]
  )
}

func exactWindowVisibilityProof(
  targetPid: pid_t,
  windowId: Int,
  bounds: [String: Double],
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?,
  windows: [[String: Any]],
  screenFrames: [CGRect]
) -> (ok: Bool, evidence: [String: Any]) {
  return exactWindowOcclusionProof(
    targetPid: targetPid,
    windowId: windowId,
    bounds: bounds,
    actionRegion: nil,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId,
    windows: windows,
    screenFrames: screenFrames
  )
}

func coordinateActionRegion(around point: CGPoint) -> CGRect {
  CGRect(x: point.x - 1, y: point.y - 1, width: 2, height: 2)
}

func exactWindowActionRegionVisibilityProof(
  targetPid: pid_t,
  windowId: Int,
  bounds: [String: Double],
  point: CGPoint,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?,
  windows: [[String: Any]],
  screenFrames: [CGRect]
) -> (ok: Bool, evidence: [String: Any]) {
  guard let x = bounds["x"],
    let y = bounds["y"],
    let width = bounds["width"],
    let height = bounds["height"],
    width > 0,
    height > 0,
    CGRect(x: x, y: y, width: width, height: height).contains(point) else {
    return (
      false,
      [
        "verified": false,
        "source": "window-server-z-order",
        "reason": "The coordinate action point must be contained by the exact target window.",
        "point": ["x": point.x, "y": point.y],
      ]
    )
  }
  return exactWindowOcclusionProof(
    targetPid: targetPid,
    windowId: windowId,
    bounds: bounds,
    actionRegion: coordinateActionRegion(around: point),
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId,
    windows: windows,
    screenFrames: screenFrames
  )
}

func quartzDisplayBounds() -> [CGRect] {
  NSScreen.screens.compactMap { screen in
    guard let number = screen.deviceDescription[
      NSDeviceDescriptionKey("NSScreenNumber")
    ] as? NSNumber else {
      return nil
    }
    return CGDisplayBounds(CGDirectDisplayID(number.uint32Value))
  }
}

func exactWindowVisibility(
  targetPid: pid_t,
  windowId: Int,
  bounds: [String: Double],
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> (ok: Bool, evidence: [String: Any]) {
  guard CGPreflightScreenCaptureAccess(),
    let windows = CGWindowListCopyWindowInfo(
      [.optionOnScreenOnly, .excludeDesktopElements],
      kCGNullWindowID
    ) as? [[String: Any]] else {
    return (
      false,
      [
        "verified": false,
        "source": "window-server-z-order",
        "reason": "Screen Recording permission and WindowServer ordering are required.",
      ]
    )
  }
  return exactWindowVisibilityProof(
    targetPid: targetPid,
    windowId: windowId,
    bounds: bounds,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId,
    windows: windows,
    screenFrames: quartzDisplayBounds()
  )
}

func exactWindowActionRegionVisibility(
  targetPid: pid_t,
  windowId: Int,
  bounds: [String: Double],
  point: CGPoint,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> (ok: Bool, evidence: [String: Any]) {
  guard CGPreflightScreenCaptureAccess(),
    let windows = CGWindowListCopyWindowInfo(
      [.optionOnScreenOnly, .excludeDesktopElements],
      kCGNullWindowID
    ) as? [[String: Any]] else {
    return (
      false,
      [
        "verified": false,
        "source": "window-server-z-order",
        "reason": "Screen Recording permission and WindowServer ordering are required.",
      ]
    )
  }
  return exactWindowActionRegionVisibilityProof(
    targetPid: targetPid,
    windowId: windowId,
    bounds: bounds,
    point: point,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId,
    windows: windows,
    screenFrames: quartzDisplayBounds()
  )
}

func secureKeyboardInputReason(pid: pid_t) -> (code: String, message: String)? {
  if IsSecureEventInputEnabled() {
    return (
      "secure-event-input-enabled",
      "Secure Event Input is enabled; keyboard injection is blocked."
    )
  }
  if let focused = focusedUIElement(pid: pid),
    axString(focused, kAXSubroleAttribute) == kAXSecureTextFieldSubrole as String {
    return (
      "secure-text-field-focused",
      "The focused Accessibility element is a secure text field."
    )
  }
  return nil
}

func verifiedKeyboardFallback(_ object: [String: Any]) {
  let actionType = object["type"] as? String ?? "key"
  let method = "keyboard-pid-fallback"
  if actionType == "paste" {
    unsupportedDispatch(
      "Public pasteboard APIs do not provide a reliable acknowledgement that the exact target consumed injected paste contents.",
      method: "pasteboard-keyboard-fallback",
      code: "paste-consumption-unverifiable"
    )
    return
  }
  guard AXIsProcessTrusted(),
    let targetIdentifier = object["targetApp"] as? String,
    let targetPid = number(object["targetPid"]).map(Int.init),
    let windowId = number(object["targetWindowId"]).map(Int.init),
    let target = liveRunningApplications().first(where: {
      Int($0.processIdentifier) == targetPid && appMatches($0, targetIdentifier)
    }) else {
    unsupportedDispatch(
      "Keyboard fallback requires Accessibility and an observed app identity with matching bundle/name, PID, and exact window id.",
      method: method
    )
    return
  }
  let visibility =
    resolvedFrontmostApplication()?.processIdentifier == target.processIdentifier
      ? "frontmost" : "background"
  guard let selection = preferredWindow(
    pid: target.processIdentifier,
    explicitWindowId: windowId
  ), number(selection.summary["windowId"]).map(Int.init) == windowId,
    selection.summary["minimized"] as? Bool != true,
    selection.summary["subrole"] as? String != "AXSystemDialog",
    let bounds = axRect(selection.element) else {
    unsupportedDispatch("The exact target window is unavailable or minimized.", method: method, visibility: visibility)
    return
  }
  guard let dispatchGuard = object["dispatchGuard"] as? [String: Any],
    number(dispatchGuard["processIdentifier"]).map(Int.init) == targetPid,
    dispatchGuard["bundleIdentifier"] as? String == target.bundleIdentifier,
    number(dispatchGuard["windowId"]).map(Int.init) == windowId,
    dispatchGuard["requireGeometry"] as? Bool == true,
    let expectedBounds = dispatchGuard["geometry"] as? [String: Any],
    coordinateRectsMatch(
      bounds,
      [
        "x": number(expectedBounds["x"]) ?? .nan,
        "y": number(expectedBounds["y"]) ?? .nan,
        "width": number(expectedBounds["width"]) ?? .nan,
        "height": number(expectedBounds["height"]) ?? .nan,
      ],
      tolerance: 0
    ) else {
    unsupportedDispatch(
      "Keyboard dispatch requires a fresh exact-window identity and geometry guard.",
      method: method,
      visibility: visibility,
      code: "keyboard-dispatch-guard-mismatch"
    )
    return
  }
  if let secure = secureKeyboardInputReason(pid: target.processIdentifier) {
    unsupportedDispatch(
      secure.message,
      method: method,
      visibility: visibility,
      code: secure.code
    )
    return
  }
  let before = exactForegroundRecipient(target: target, windowId: windowId)
  let trustedOverlayPid = number(dispatchGuard["trustedOverlayPid"]).map(pid_t.init)
  let trustedOverlayWindowId = number(dispatchGuard["trustedOverlayWindowId"]).map(Int.init)
  let initialVisibility = exactWindowVisibility(
    targetPid: target.processIdentifier,
    windowId: windowId,
    bounds: bounds,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  var initialEvidence = before.evidence
  initialEvidence["visibility"] = initialVisibility.evidence
  guard before.ok, initialVisibility.ok else {
    unsupportedDispatch(
      "Keyboard fallback requires a fully visible foreground exact-window recipient.",
      method: method,
      visibility: visibility,
      code: "verified-foreground-recipient-required",
      extra: [
        "recipientBefore": initialEvidence,
      ]
    )
    return
  }
  let pid = target.processIdentifier
  var events: [CGEvent] = []
  var canonicalModifiers: [String] = []
  var inputKind = "key"
  if actionType == "type" || actionType == "typeText" {
    guard let text = object["text"] as? String, !text.isEmpty,
      text.utf16.count <= 4096 else {
      unsupportedDispatch("typeText requires text.", method: method, visibility: visibility)
      return
    }
    guard let createdDown = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: true),
      let createdUp = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: false) else {
      unsupportedDispatch("Could not create Unicode keyboard events.", method: method, visibility: visibility)
      return
    }
    let utf16 = Array(text.utf16)
    utf16.withUnsafeBufferPointer { buffer in
      createdDown.keyboardSetUnicodeString(
        stringLength: buffer.count,
        unicodeString: buffer.baseAddress
      )
      createdUp.keyboardSetUnicodeString(
        stringLength: buffer.count,
        unicodeString: buffer.baseAddress
      )
    }
    events = [createdDown, createdUp]
    inputKind = "unicode-event-payload"
  } else {
    let key = object["key"] as? String ?? ""
    guard let code = keyCode(key),
      let modifiers = canonicalKeyboardModifiers(object["modifiers"] as? [String] ?? []) else {
      unsupportedDispatch("The requested key has no supported public virtual-key mapping.", method: method, visibility: visibility)
      return
    }
    canonicalModifiers = modifiers
    for modifier in modifiers {
      guard let modifierCode = modifierKeyCode(modifier),
        let event = CGEvent(keyboardEventSource: nil, virtualKey: modifierCode, keyDown: true) else {
        unsupportedDispatch("Could not create modifier keyboard events.", method: method, visibility: visibility)
        return
      }
      events.append(event)
    }
    guard let createdDown = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true),
      let createdUp = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false) else {
      unsupportedDispatch("Could not create keyboard events.", method: method, visibility: visibility)
      return
    }
    let flags = eventFlags(modifiers)
    createdDown.flags = flags
    createdUp.flags = flags
    events.append(contentsOf: [createdDown, createdUp])
    for modifier in modifiers.reversed() {
      guard let modifierCode = modifierKeyCode(modifier),
        let event = CGEvent(keyboardEventSource: nil, virtualKey: modifierCode, keyDown: false) else {
        unsupportedDispatch("Could not create modifier release events.", method: method, visibility: visibility)
        return
      }
      events.append(event)
    }
  }
  let dispatchRecipient = exactForegroundRecipient(
    target: target,
    windowId: windowId
  )
  let dispatchVisibility = exactWindowVisibility(
    targetPid: target.processIdentifier,
    windowId: windowId,
    bounds: bounds,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  var dispatchEvidence = dispatchRecipient.evidence
  dispatchEvidence["visibility"] = dispatchVisibility.evidence
  guard dispatchRecipient.ok, dispatchVisibility.ok,
    secureKeyboardInputReason(pid: pid) == nil else {
    unsupportedDispatch(
      "Keyboard recipient, visibility, or secure-input state changed while preparing the event; nothing was dispatched.",
      method: method,
      visibility: visibility,
      code: "keyboard-recipient-focus-drift",
      extra: [
        "recipientInitial": initialEvidence,
        "recipientBefore": dispatchEvidence,
      ]
    )
    return
  }
  for event in events {
    event.postToPid(pid)
  }
  usleep(20_000)
  let after = exactForegroundRecipient(target: target, windowId: windowId)
  let afterVisibility = exactWindowVisibility(
    targetPid: target.processIdentifier,
    windowId: windowId,
    bounds: bounds,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  var afterEvidence = after.evidence
  afterEvidence["visibility"] = afterVisibility.evidence
  guard after.ok, afterVisibility.ok,
    secureKeyboardInputReason(pid: pid) == nil else {
    json([
      "ok": false,
      "method": method,
      "targetVisibility": visibility,
      "dispatchMode": "verified-foreground-fallback",
      "dispatchState": "partial",
      "dispatched": true,
      "recipientInitial": initialEvidence,
      "recipientBefore": dispatchEvidence,
      "recipientAfter": afterEvidence,
      "error": "Keyboard recipient, visibility, or secure-input state changed after event dispatch.",
      "limitation": [
        "code": "keyboard-recipient-focus-drift",
        "message": "The keyboard event sequence was posted, but exact recipient proof changed before completion; application state may require reconciliation.",
      ],
      "executionEvidence": [
        "strength": "dispatch-only-partial",
        "consumptionAcknowledged": false,
        "verifiedBy": ["pid-targeted-event-post"],
      ],
    ])
    return
  }
  json([
    "ok": true,
    "method": method,
    "targetVisibility": visibility,
    "dispatchMode": "verified-foreground-fallback",
    "dispatchState": "complete",
    "dispatched": true,
    "recipientInitial": initialEvidence,
    "recipientBefore": dispatchEvidence,
    "recipientAfter": afterEvidence,
    "inputKind": inputKind,
    "modifiers": canonicalModifiers,
    "executionEvidence": [
      "strength": "recipient-stable",
      "consumptionAcknowledged": false,
      "verifiedBy": [
        "pid-targeted-event-post",
        "foreground-exact-window-before-after",
        "full-target-bounds-occlusion-scan",
        "secure-input-disabled",
      ],
    ],
  ])
}

func unsupportedPointerAction(_ object: [String: Any]) {
  let type = object["type"] as? String ?? "pointer"
  unsupportedDispatch(
    "Public APIs do not provide verified background exact-window routing for \(type); no raw pointer event was posted.",
    method: "pointer-routing",
    code: "background-exact-window-routing-unsupported"
  )
}

enum CoordinateHitTestOutcome {
  case actionable(element: AXUIElement, candidate: [String: Any], action: String)
  case noActionableContent
  case trustedOverlayCover
  case rejected(diagnostics: [String: Any])
}

func coordinateHitRejection(
  stage: String,
  reason: String,
  facts: [String: Any] = [:]
) -> CoordinateHitTestOutcome {
  var diagnostics: [String: Any] = [
    "version": "coordinate-hit-test-v1",
    "stage": stage,
    "reason": reason,
  ]
  for (key, value) in facts {
    diagnostics[key] = value
  }
  return .rejected(diagnostics: diagnostics)
}

func coordinateDiagnosticRole(_ role: String?) -> String {
  guard let role = role else {
    return "unavailable"
  }
  return role == kAXWindowRole ? "window" : "non-window"
}

func coordinateHitWindowIdentity(
  hitPid: pid_t,
  hitWindowId: Int?,
  targetPid: pid_t,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> CoordinateHitTestOutcome? {
  if let trustedOverlayPid = trustedOverlayPid,
    let trustedOverlayWindowId = trustedOverlayWindowId,
    hitPid == trustedOverlayPid,
    hitWindowId == trustedOverlayWindowId {
    return .trustedOverlayCover
  }
  return hitPid == targetPid
    ? nil
    : coordinateHitRejection(
      stage: "hit-identity",
      reason: "pid-mismatch"
    )
}

struct TrustedOverlayWindowIdentityResult {
  let windowId: Int?
  let status: String
}

func trustedOverlayWindowIdentity(
  pid: pid_t,
  summary: [String: Any],
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?,
  windowInfo: [[String: Any]]? = nil
) -> TrustedOverlayWindowIdentityResult {
  guard let trustedOverlayPid = trustedOverlayPid,
    let trustedOverlayWindowId = trustedOverlayWindowId,
    trustedOverlayWindowId > 0 else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "trusted-identity-missing"
    )
  }
  guard pid == trustedOverlayPid else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "trusted-pid-mismatch"
    )
  }
  guard let windows = windowInfo ?? (
      CGWindowListCopyWindowInfo(
        [.optionOnScreenOnly, .excludeDesktopElements],
        kCGNullWindowID
      ) as? [[String: Any]]
    ) else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "window-list-unavailable"
    )
  }
  guard let candidate = windows.first(where: {
      number($0[kCGWindowNumber as String]).map(Int.init) ==
        trustedOverlayWindowId
    }) else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "trusted-window-missing"
    )
  }
  guard pid_t(number(candidate[kCGWindowOwnerPID as String]) ?? -1) == pid else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "trusted-owner-pid-mismatch"
    )
  }
  guard let bounds = candidate[kCGWindowBounds as String] as? [String: Any],
    let x = number(bounds["X"]),
    let y = number(bounds["Y"]),
    let width = number(bounds["Width"]),
    let height = number(bounds["Height"]),
    let position = summary["position"] as? [String: Double],
    let size = summary["size"] as? [String: Double],
    let positionX = position["x"],
    let positionY = position["y"],
    let summaryWidth = size["width"],
    let summaryHeight = size["height"] else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "geometry-unavailable"
    )
  }
  guard abs(positionX - x) < 2,
    abs(positionY - y) < 2,
    abs(summaryWidth - width) < 2,
    abs(summaryHeight - height) < 2 else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "geometry-mismatch"
    )
  }
  let axTitle = summary["title"] as? String ?? ""
  let windowServerTitle = candidate[kCGWindowName as String] as? String ?? ""
  guard axTitle == windowServerTitle else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "title-mismatch"
    )
  }
  let hasIndistinguishableWindow = windows.contains { window in
    let windowId = number(window[kCGWindowNumber as String]).map(Int.init)
    guard windowId != trustedOverlayWindowId,
      pid_t(number(window[kCGWindowOwnerPID as String]) ?? -1) == pid,
      (window[kCGWindowName as String] as? String ?? "") == axTitle,
      let otherBounds = window[kCGWindowBounds as String] as? [String: Any],
      let otherX = number(otherBounds["X"]),
      let otherY = number(otherBounds["Y"]),
      let otherWidth = number(otherBounds["Width"]),
      let otherHeight = number(otherBounds["Height"])
    else {
      return false
    }
    return abs(positionX - otherX) < 2 &&
      abs(positionY - otherY) < 2 &&
      abs(summaryWidth - otherWidth) < 2 &&
      abs(summaryHeight - otherHeight) < 2
  }
  guard !hasIndistinguishableWindow else {
    return TrustedOverlayWindowIdentityResult(
      windowId: nil,
      status: "indistinguishable-window"
    )
  }
  return TrustedOverlayWindowIdentityResult(
    windowId: trustedOverlayWindowId,
    status: "matched"
  )
}

func trustedOverlayWindowIdentifier(
  pid: pid_t,
  summary: [String: Any],
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?,
  windowInfo: [[String: Any]]? = nil
) -> Int? {
  return trustedOverlayWindowIdentity(
    pid: pid,
    summary: summary,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId,
    windowInfo: windowInfo
  ).windowId
}

struct ContainingWindowIdentityResult {
  let windowId: Int?
  let status: String
  let trustedOverlayStatus: String
  let windowPid: pid_t?
}

func containingWindowIdentityResult(
  element: AXUIElement,
  pid: pid_t,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> ContainingWindowIdentityResult {
  var windowElement: AXUIElement?
  if axString(element, kAXRoleAttribute) == kAXWindowRole {
    windowElement = element
  } else {
    var value: CFTypeRef?
    if AXUIElementCopyAttributeValue(
      element,
      kAXWindowAttribute as CFString,
      &value
    ) == .success, let value = value,
      CFGetTypeID(value) == AXUIElementGetTypeID() {
      windowElement = (value as! AXUIElement)
    }
  }
  guard let windowElement = windowElement else {
    return ContainingWindowIdentityResult(
      windowId: nil,
      status: "window-element-unavailable",
      trustedOverlayStatus: "not-evaluated",
      windowPid: nil
    )
  }
  var windowPid: pid_t = 0
  guard AXUIElementGetPid(windowElement, &windowPid) == .success else {
    return ContainingWindowIdentityResult(
      windowId: nil,
      status: "window-pid-unavailable",
      trustedOverlayStatus: "not-evaluated",
      windowPid: nil
    )
  }
  guard windowPid == pid else {
    return ContainingWindowIdentityResult(
      windowId: nil,
      status: "window-pid-mismatch",
      trustedOverlayStatus: "not-evaluated",
      windowPid: windowPid
    )
  }
  let summary = windowSummary(windowElement, pid: pid)
  let trusted = trustedOverlayWindowIdentity(
    pid: pid,
    summary: summary,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  if let trustedIdentifier = trusted.windowId {
    return ContainingWindowIdentityResult(
      windowId: trustedIdentifier,
      status: "resolved-trusted-overlay",
      trustedOverlayStatus: trusted.status,
      windowPid: windowPid
    )
  }
  let genericIdentifier = windowIdentifier(
    pid: pid,
    summary: summary
  )
  return ContainingWindowIdentityResult(
    windowId: genericIdentifier,
    status: genericIdentifier == nil ? "window-id-unresolved" : "resolved-generic",
    trustedOverlayStatus: trusted.status,
    windowPid: windowPid
  )
}

func containingWindowIdentity(
  element: AXUIElement,
  pid: pid_t,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> Int? {
  return containingWindowIdentityResult(
    element: element,
    pid: pid,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  ).windowId
}

func coordinateWindowBoundaryMatches(
  elementPid: pid_t,
  role: String?,
  elementWindowId: Int?,
  targetPid: pid_t,
  targetWindowId: Int
) -> Bool {
  return elementPid == targetPid &&
    role == kAXWindowRole &&
    elementWindowId == targetWindowId
}

func hitTestExactWindowTarget(
  pid: pid_t,
  window: AXUIElement,
  targetWindowId: Int,
  point: CGPoint,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) -> CoordinateHitTestOutcome {
  var hit: AXUIElement?
  let hitError = AXUIElementCopyElementAtPosition(
    AXUIElementCreateApplication(pid),
    Float(point.x),
    Float(point.y),
    &hit
  )
  guard hitError == .success, let hit = hit else {
    return coordinateHitRejection(
      stage: "initial-hit",
      reason: "element-lookup-failed",
      facts: [
        "axError": Int(hitError.rawValue),
        "targetPid": Int(pid),
        "targetWindowId": targetWindowId,
        "trustedOverlayPid": trustedOverlayPid.map(Int.init) as Any,
        "trustedOverlayWindowId": trustedOverlayWindowId as Any,
      ]
    )
  }
  let hitRole = axString(hit, kAXRoleAttribute)
  var hitPid: pid_t = 0
  guard AXUIElementGetPid(hit, &hitPid) == .success else {
    return coordinateHitRejection(
      stage: "initial-hit",
      reason: "hit-pid-unavailable",
      facts: [
        "targetPid": Int(pid),
        "targetWindowId": targetWindowId,
        "hitRole": coordinateDiagnosticRole(hitRole),
      ]
    )
  }
  let hitIdentity = containingWindowIdentityResult(
    element: hit,
    pid: hitPid,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  if let identityOutcome = coordinateHitWindowIdentity(
    hitPid: hitPid,
    hitWindowId: hitIdentity.windowId,
    targetPid: pid,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  ) {
    switch identityOutcome {
    case .trustedOverlayCover:
      return identityOutcome
    case .rejected:
      return coordinateHitRejection(
        stage: "hit-identity",
        reason: "foreign-window",
        facts: [
          "targetPid": Int(pid),
          "targetWindowId": targetWindowId,
          "hitPid": Int(hitPid),
          "hitRole": coordinateDiagnosticRole(hitRole),
          "hitWindowId": hitIdentity.windowId as Any,
          "hitIdentityStatus": hitIdentity.status,
          "trustedOverlayStatus": hitIdentity.trustedOverlayStatus,
          "trustedOverlayPid": trustedOverlayPid.map(Int.init) as Any,
          "trustedOverlayWindowId": trustedOverlayWindowId as Any,
        ]
      )
    default:
      return coordinateHitRejection(
        stage: "hit-identity",
        reason: "unexpected-classification"
      )
    }
  }
  var current: AXUIElement? = hit
  var target: (AXUIElement, [String: Any], String)?
  var conflictingRole = false
  let targetWindowBounds = axRect(window)
  var depth = 0
  while let element = current, depth < 32 {
    var elementPid: pid_t = 0
    guard AXUIElementGetPid(element, &elementPid) == .success else {
      return coordinateHitRejection(
        stage: "parent-traversal",
        reason: "element-pid-unavailable",
        facts: [
          "depth": depth,
          "targetPid": Int(pid),
          "targetWindowId": targetWindowId,
        ]
      )
    }
    guard elementPid == pid else {
      return coordinateHitRejection(
        stage: "parent-traversal",
        reason: "element-pid-mismatch",
        facts: [
          "depth": depth,
          "targetPid": Int(pid),
          "targetWindowId": targetWindowId,
          "elementPid": Int(elementPid),
        ]
      )
    }
    let role = axString(element, kAXRoleAttribute)
    let elementIdentity = role == kAXWindowRole
      ? containingWindowIdentityResult(
        element: element,
        pid: elementPid,
        trustedOverlayPid: trustedOverlayPid,
        trustedOverlayWindowId: trustedOverlayWindowId
      )
      : nil
    let isExactWindowBoundary = sameAxElement(window, element) ||
      coordinateWindowBoundaryMatches(
        elementPid: elementPid,
        role: role,
        elementWindowId: elementIdentity?.windowId,
        targetPid: pid,
        targetWindowId: targetWindowId
      )
    if isExactWindowBoundary {
      if conflictingRole {
        return coordinateHitRejection(
          stage: "parent-traversal",
          reason: "conflicting-role",
          facts: [
            "depth": depth,
            "targetPid": Int(pid),
            "targetWindowId": targetWindowId,
            "elementRole": coordinateDiagnosticRole(role),
            "elementWindowId": elementIdentity?.windowId as Any,
          ]
        )
      }
      if let target = target {
        return .actionable(
          element: target.0,
          candidate: target.1,
          action: target.2
        )
      }
      return .noActionableContent
    }
    let pressable = axPressable(element)
    let writable = axAttributeSettable(element, kAXValueAttribute)
    let bounds = axRect(element)
    let classification = coordinateTraversalClassification(
      role: role,
      pressable: pressable,
      writable: writable,
      depth: depth,
      matchesTargetWindowBounds: coordinateRectsMatch(bounds, targetWindowBounds)
    )
    let update = coordinateTraversalUpdate(
      conflictingRole: conflictingRole,
      hasTarget: target != nil,
      classification: classification
    )
    conflictingRole = update.conflictingRole
    switch classification {
    case .unsupportedActionable:
      break
    case let .supportedAction(action):
      if update.acceptsSupportedAction {
        var candidate = axElementCandidate(element) ?? [:]
        candidate["role"] = role
        candidate["pressable"] = pressable
        candidate["writable"] = writable
        candidate["bounds"] = candidate["bounds"] ?? bounds
        candidate["center"] = candidate["center"] ?? ["x": point.x, "y": point.y]
        target = (element, candidate, action)
      }
    case .continueTraversal:
      break
    }
    var parent: CFTypeRef?
    if AXUIElementCopyAttributeValue(
      element,
      kAXParentAttribute as CFString,
      &parent
    ) == .success, let parent = parent,
      CFGetTypeID(parent) == AXUIElementGetTypeID() {
      current = (parent as! AXUIElement)
    } else {
      return coordinateHitRejection(
        stage: "parent-traversal",
        reason: "parent-exhausted",
        facts: [
          "depth": depth,
          "targetPid": Int(pid),
          "targetWindowId": targetWindowId,
          "hitPid": Int(hitPid),
          "hitRole": coordinateDiagnosticRole(hitRole),
          "hitWindowId": hitIdentity.windowId as Any,
          "hitIdentityStatus": hitIdentity.status,
          "trustedOverlayStatus": hitIdentity.trustedOverlayStatus,
          "elementRole": coordinateDiagnosticRole(role),
          "elementWindowId": elementIdentity?.windowId as Any,
          "elementIdentityStatus": elementIdentity?.status as Any,
        ]
      )
    }
    depth += 1
  }
  return coordinateHitRejection(
    stage: "parent-traversal",
    reason: "depth-limit",
    facts: [
      "depth": depth,
      "targetPid": Int(pid),
      "targetWindowId": targetWindowId,
      "hitPid": Int(hitPid),
      "hitRole": coordinateDiagnosticRole(hitRole),
      "hitWindowId": hitIdentity.windowId as Any,
      "hitIdentityStatus": hitIdentity.status,
      "trustedOverlayStatus": hitIdentity.trustedOverlayStatus,
    ]
  )
}

func verifiedCoordinateFallback(
  target: NSRunningApplication,
  windowId: Int,
  point: CGPoint,
  visibility: String,
  trustedOverlayPid: pid_t?,
  trustedOverlayWindowId: Int?
) {
  let method = "coordinate-pid-fallback"
  guard CGPreflightScreenCaptureAccess() else {
    unsupportedDispatch(
      "Coordinate fallback requires Screen Recording permission for exact-window visibility evidence; nothing was dispatched.",
      method: method,
      visibility: visibility,
      code: "screen-recording-permission-required"
    )
    return
  }
  guard let selection = preferredWindow(
    pid: target.processIdentifier,
    explicitWindowId: windowId
  ), number(selection.summary["windowId"]).map(Int.init) == windowId,
    let bounds = axRect(selection.element) else {
    unsupportedDispatch(
      "Coordinate fallback requires the bound exact window geometry; nothing was dispatched.",
      method: method,
      visibility: visibility,
      code: "coordinate-window-geometry-unavailable"
    )
    return
  }
  let initialRecipient = exactForegroundCoordinateRecipient(
    target: target,
    windowId: windowId,
    point: point,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  let initialVisibility = exactWindowActionRegionVisibility(
    targetPid: target.processIdentifier,
    windowId: windowId,
    bounds: bounds,
    point: point,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  guard initialRecipient.ok, initialVisibility.ok else {
    unsupportedDispatch(
      "Coordinate fallback requires a verified foreground exact-window recipient; background or occluded targets are not dispatched.",
      method: method,
      visibility: visibility,
      code: "verified-foreground-recipient-required",
      extra: [
        "recipientInitial": initialRecipient.evidence,
        "visibilityInitial": initialVisibility.evidence,
      ]
    )
    return
  }
  guard let down = CGEvent(
    mouseEventSource: nil,
    mouseType: .leftMouseDown,
    mouseCursorPosition: point,
    mouseButton: .left
  ), let up = CGEvent(
    mouseEventSource: nil,
    mouseType: .leftMouseUp,
    mouseCursorPosition: point,
    mouseButton: .left
  ) else {
    unsupportedDispatch(
      "Could not create the exact-window coordinate click events.",
      method: method,
      visibility: visibility,
      code: "coordinate-event-creation-failed"
    )
    return
  }
  down.setIntegerValueField(.mouseEventClickState, value: 1)
  up.setIntegerValueField(.mouseEventClickState, value: 1)
  let dispatchRecipient = exactForegroundCoordinateRecipient(
    target: target,
    windowId: windowId,
    point: point,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  let dispatchVisibility = exactWindowActionRegionVisibility(
    targetPid: target.processIdentifier,
    windowId: windowId,
    bounds: bounds,
    point: point,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  guard dispatchRecipient.ok, dispatchVisibility.ok else {
    unsupportedDispatch(
      "Coordinate recipient focus drifted while preparing the event; nothing was dispatched.",
      method: method,
      visibility: visibility,
      code: "coordinate-recipient-focus-drift",
      extra: [
        "recipientInitial": initialRecipient.evidence,
        "recipientBefore": dispatchRecipient.evidence,
        "visibilityBefore": dispatchVisibility.evidence,
      ]
    )
    return
  }
  let pid = target.processIdentifier
  down.postToPid(pid)
  up.postToPid(pid)
  usleep(20_000)
  let recipientAfter = exactForegroundCoordinateRecipient(
    target: target,
    windowId: windowId,
    point: point,
    trustedOverlayPid: trustedOverlayPid,
    trustedOverlayWindowId: trustedOverlayWindowId
  )
  let executionEvidence: [String: Any] = [
    "strength": "recipient-stable",
    "consumptionAcknowledged": false,
    "verifiedBy": [
      "workspace-frontmost-application",
      "system-focused-application",
      "system-focused-exact-window",
      "post-dispatch-recipient-stability",
    ],
  ]
  guard recipientAfter.ok else {
    json([
      "ok": false,
      "method": method,
      "targetVisibility": visibility,
      "point": ["x": point.x, "y": point.y],
      "dispatchMode": "verified-foreground-fallback",
      "dispatchState": "partial",
      "dispatched": true,
      "recipientInitial": initialRecipient.evidence,
      "recipientBefore": dispatchRecipient.evidence,
      "recipientAfter": recipientAfter.evidence,
      "executionEvidence": executionEvidence,
      "error": "Coordinate recipient focus drifted after the paired event dispatch.",
      "limitation": [
        "code": "coordinate-recipient-focus-drift",
        "message": "The leftDown/leftUp pair was posted, but recipient proof changed before completion.",
      ],
    ])
    return
  }
  json([
    "ok": true,
    "method": method,
    "targetVisibility": visibility,
    "point": ["x": point.x, "y": point.y],
    "dispatchMode": "verified-foreground-fallback",
    "dispatchState": "complete",
    "dispatched": true,
    "recipientInitial": initialRecipient.evidence,
    "recipientBefore": dispatchRecipient.evidence,
    "recipientAfter": recipientAfter.evidence,
    "executionEvidence": executionEvidence,
  ])
}

func coordinateClick(_ object: [String: Any]) {
  let coordinateX = number(object["x"])
  let coordinateY = number(object["y"])
  let point = CGPoint(x: coordinateX ?? 0, y: coordinateY ?? 0)
  var visibility = "unknown"
  func unsupported(_ message: String) {
    unsupportedDispatch(
      message,
      method: "accessibility-coordinate-action",
      visibility: visibility,
      extra: ["point": ["x": point.x, "y": point.y]]
    )
  }
  guard AXIsProcessTrusted(),
    coordinateX?.isFinite == true,
    coordinateY?.isFinite == true,
    let targetIdentifier = object["targetApp"] as? String,
    let windowId = number(object["targetWindowId"]).map(Int.init),
    let targetPid = number(object["targetPid"]).map(Int.init),
    let target = liveRunningApplications().first(where: {
      Int($0.processIdentifier) == targetPid && appMatches($0, targetIdentifier)
    }) else {
    unsupported("click requires Accessibility, finite coordinates, a running target app, and an exact window id.")
    return
  }
  visibility =
    resolvedFrontmostApplication()?.processIdentifier == target.processIdentifier
      ? "frontmost"
      : "background"
  guard let selection = preferredWindow(
    pid: target.processIdentifier,
    explicitWindowId: windowId
  ), selection.summary["minimized"] as? Bool != true,
    let bounds = axRect(selection.element),
    let x = bounds["x"],
    let y = bounds["y"],
    let width = bounds["width"],
    let height = bounds["height"],
    CGRect(x: x, y: y, width: width, height: height).contains(point) else {
    unsupported("The exact target window is unavailable, minimized, or does not contain the coordinate.")
    return
  }
  if let guardObject = object["dispatchGuard"] as? [String: Any] {
    guard number(guardObject["processIdentifier"]).map(Int.init) == targetPid,
      guardObject["bundleIdentifier"] as? String == target.bundleIdentifier,
      number(guardObject["windowId"]).map(Int.init) == windowId else {
      unsupported("The exact application/window dispatch guard no longer matches.")
      return
    }
    if guardObject["requireGeometry"] as? Bool == true {
      guard let geometry = guardObject["geometry"] as? [String: Any],
        let expectedX = number(geometry["x"]),
        let expectedY = number(geometry["y"]),
        let expectedWidth = number(geometry["width"]),
        let expectedHeight = number(geometry["height"]),
        expectedWidth > 0,
        expectedHeight > 0,
        x == expectedX,
        y == expectedY,
        width == expectedWidth,
        height == expectedHeight else {
        unsupported("The exact target window geometry changed before dispatch.")
        return
      }
    }
  }
  let hitTest = hitTestExactWindowTarget(
    pid: target.processIdentifier,
    window: selection.element,
    targetWindowId: windowId,
    point: point,
    trustedOverlayPid:
      (object["dispatchGuard"] as? [String: Any])
        .flatMap { number($0["trustedOverlayPid"]).map(pid_t.init) },
    trustedOverlayWindowId:
      (object["dispatchGuard"] as? [String: Any])
        .flatMap { number($0["trustedOverlayWindowId"]).map(Int.init) }
  )
  guard case let .actionable(element, candidate, action) = hitTest else {
    let allowsCoordinateFallback: Bool
    switch hitTest {
    case .noActionableContent, .trustedOverlayCover:
      allowsCoordinateFallback = true
    default:
      allowsCoordinateFallback = false
    }
    if allowsCoordinateFallback {
      verifiedCoordinateFallback(
        target: target,
        windowId: windowId,
        point: point,
        visibility: visibility,
        trustedOverlayPid:
          (object["dispatchGuard"] as? [String: Any])
            .flatMap { number($0["trustedOverlayPid"]).map(pid_t.init) },
        trustedOverlayWindowId:
          (object["dispatchGuard"] as? [String: Any])
            .flatMap { number($0["trustedOverlayWindowId"]).map(Int.init) }
      )
    } else if case let .rejected(diagnostics) = hitTest {
      unsupportedDispatch(
        "The coordinate did not resolve through a verified exact-window AX hierarchy.",
        method: "accessibility-coordinate-action",
        visibility: visibility,
        extra: [
          "point": ["x": point.x, "y": point.y],
          "coordinateHitTest": diagnostics,
        ]
      )
    } else {
      unsupported("The coordinate did not resolve through a verified exact-window AX hierarchy.")
    }
    return
  }
  let result: AXError
  if action == "press" {
    result = AXUIElementPerformAction(element, kAXPressAction as CFString)
  } else {
    guard axAttributeSettable(element, kAXFocusedAttribute) else {
      unsupported("The exact writable target cannot accept AX focus.")
      return
    }
    result = AXUIElementSetAttributeValue(
      element,
      kAXFocusedAttribute as CFString,
      kCFBooleanTrue
    )
  }
  guard result == .success else {
    unsupported("Exact-window AX \(action) failed: \(result.rawValue).")
    return
  }
  json([
    "ok": true,
    "method": action == "press" ? "accessibility-press" : "accessibility-focus",
    "targetVisibility": visibility,
    "point": ["x": point.x, "y": point.y],
    "matchStatus": "unique",
    "matchedElement": candidate,
    "dispatchMode": "target-bound-background",
    "dispatched": true,
  ])
}

func setText(_ object: [String: Any]) throws {
  guard AXIsProcessTrusted() else {
    throw targetBoundActionError(
      "Accessibility permission is required before setting AX text",
      method: "accessibility-set-value"
    )
  }
  guard let targetIdentifier = object["targetApp"] as? String else {
    throw targetBoundActionError("setText requires targetApp", method: "accessibility-set-value")
  }
  guard let query = object["query"] as? String, !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
    throw targetBoundActionError("setText requires a non-empty query", method: "accessibility-set-value")
  }
  guard let text = object["text"] as? String else {
    throw targetBoundActionError(
      "setText requires text",
      method: "accessibility-set-value",
      query: query
    )
  }
  guard let target = targetApplication(targetIdentifier) else {
    throw targetBoundActionError(
      "Target app \(targetIdentifier) is not running",
      method: "accessibility-set-value",
      query: query
    )
  }
  guard let targetWindowId = number(object["targetWindowId"]).map(Int.init) else {
    throw targetBoundActionError(
      "setText requires an exact target window id",
      method: "accessibility-set-value",
      query: query
    )
  }
  guard let selection = preferredWindow(
    pid: target.processIdentifier,
    explicitWindowId: targetWindowId
  ), selection.summary["minimized"] as? Bool != true else {
    throw targetBoundActionError(
      "Explicit target window id \(targetWindowId) was unavailable or minimized; no fallback window was selected",
      method: "accessibility-set-value",
      query: query
    )
  }
  let window = selection.element
  let frontmost = resolvedFrontmostApplication()
  let targetVisibility = frontmost?.processIdentifier == target.processIdentifier ? "frontmost" : "background"
  guard let selector = object["selector"] as? [String: Any],
    isValidAccessibilityCandidateSelector(selector) else {
    throw targetBoundActionError(
      "setText requires a valid observed AX candidate selector",
      method: "accessibility-set-value",
      query: query,
      matchStatus: "invalid-selector"
    )
  }
  let matched = matchingWritableElements(
    window: window,
    query: query,
    limit: 2,
    selector: selector
  )
  if matched.truncated {
    throw targetBoundActionError(
      "Writable AX text match is ambiguous because traversal was truncated",
      method: "accessibility-set-value",
      query: query,
      matchStatus: "incomplete",
      candidates: matched.matches.map { $0.1 }
    )
  }
  if matched.matches.isEmpty {
    throw targetBoundActionError(
      "No writable AX text element matched the observed candidate selector for query: \(query)",
      method: "accessibility-set-value",
      query: query,
      matchStatus: "none"
    )
  }
  if matched.matches.count > 1 {
    throw targetBoundActionError(
      "Multiple writable AX text elements matched query: \(query)",
      method: "accessibility-set-value",
      query: query,
      matchStatus: "multiple",
      candidates: matched.matches.map { $0.1 }
    )
  }
  let (element, candidate) = matched.matches[0]
  guard axAttributeSettable(element, kAXValueAttribute) else {
    throw targetBoundActionError(
      "Matched AX element is not writable",
      method: "accessibility-set-value",
      query: query,
      matchStatus: "none",
      candidates: [candidate]
    )
  }
  guard axHasStringValue(element, kAXValueAttribute) else {
    json([
      "ok": false,
      "method": "accessibility-set-value",
      "query": query,
      "matchStatus": "unique",
      "matchedElement": candidate,
      "dispatchMode": "unsupported",
      "dispatched": false,
      "limitation": [
        "code": "ax-string-value-required",
        "message": "The matched writable AXValue is not a string value.",
      ],
    ])
    return
  }
  let result = AXUIElementSetAttributeValue(element, kAXValueAttribute as CFString, text as CFTypeRef)
  guard result == .success else {
    throw targetBoundActionError(
      "AX set value failed: \(result.rawValue)",
      method: "accessibility-set-value",
      query: query,
      matchStatus: "unique",
      candidates: [candidate]
    )
  }
  json([
    "ok": true,
    "method": "accessibility-set-value",
    "targetVisibility": targetVisibility,
    "query": query,
    "matchStatus": "unique",
    "matchedElement": candidate,
    "characterCount": text.count,
    "valueType": "string",
    "dispatchMode": "target-bound-background",
    "dispatched": true,
  ])
}

func selectedTextRanges(
  value: String,
  selectionType: String,
  text: String,
  prefix: String?,
  suffix: String?
) -> [NSRange] {
  let nsValue = value as NSString
  var ranges: [NSRange] = []
  var search = NSRange(location: 0, length: nsValue.length)
  while search.length > 0 {
    let found = nsValue.range(of: text, options: [], range: search)
    if found.location == NSNotFound { break }
    let before = found.location
    let after = found.location + found.length
    let prefixMatches = prefix == nil ||
      (before >= (prefix! as NSString).length &&
        nsValue.substring(with: NSRange(
          location: before - (prefix! as NSString).length,
          length: (prefix! as NSString).length
        )) == prefix!)
    let suffixMatches = suffix == nil ||
      (after + (suffix! as NSString).length <= nsValue.length &&
        nsValue.substring(with: NSRange(
          location: after,
          length: (suffix! as NSString).length
        )) == suffix!)
    if prefixMatches && suffixMatches {
      ranges.append(selectionType == "text"
        ? found
        : NSRange(
            location: selectionType == "cursor_before"
              ? found.location
              : found.location + found.length,
            length: 0
          ))
    }
    let firstCharacter = nsValue.rangeOfComposedCharacterSequence(at: found.location)
    let next = NSMaxRange(firstCharacter)
    search = NSRange(location: next, length: max(nsValue.length - next, 0))
  }
  return ranges
}

func selectText(_ object: [String: Any]) throws {
  let method = "accessibility-set-selected-text-range"
  guard AXIsProcessTrusted() else {
    throw targetBoundActionError("Accessibility permission is required before selecting AX text", method: method)
  }
  guard let targetIdentifier = object["targetApp"] as? String,
    let query = object["query"] as? String,
    let targetWindowId = number(object["targetWindowId"]).map(Int.init),
    let selector = object["selector"] as? [String: Any],
    isValidAccessibilityCandidateSelector(selector),
    let target = targetApplication(targetIdentifier),
    let window = preferredWindow(
      pid: target.processIdentifier,
      explicitWindowId: targetWindowId
    )?.element else {
    throw targetBoundActionError("selectText requires one resolved target app, window, and observed AX selector", method: method)
  }
  let matched = matchingWritableElements(
    window: window,
    query: query,
    limit: 2,
    selector: selector
  )
  guard !matched.truncated, matched.matches.count == 1 else {
    throw targetBoundActionError(
      "selectText requires one unique writable AX candidate",
      method: method,
      query: query,
      matchStatus: matched.truncated ? "incomplete" : matched.matches.isEmpty ? "none" : "multiple",
      candidates: matched.matches.map { $0.1 }
    )
  }
  let (element, candidate) = matched.matches[0]
  guard axAttributeSettable(element, kAXSelectedTextRangeAttribute),
    let value = axString(element, kAXValueAttribute) else {
    json([
      "ok": false,
      "method": method,
      "matchStatus": "unique",
      "matchedElement": candidate,
      "dispatchMode": "unsupported",
      "dispatched": false,
      "limitation": [
        "code": "ax-selected-text-range-unsupported",
        "message": "The matched text control does not expose a settable AXSelectedTextRange string range.",
      ],
    ])
    return
  }
  let selectionType = object["selectionType"] as? String ?? ""
  let selectionText = object["text"] as? String
  let prefix = object["prefix"] as? String
  let suffix = object["suffix"] as? String
  guard ["text", "cursor_before", "cursor_after"].contains(selectionType),
    let selectionText = selectionText,
    !selectionText.isEmpty else {
    throw targetBoundActionError(
      "selectText requires selectionType text, cursor_before, or cursor_after and non-empty text",
      method: method,
      query: query
    )
  }
  let ranges = selectedTextRanges(
    value: value,
    selectionType: selectionType,
    text: selectionText,
    prefix: prefix,
    suffix: suffix
  )
  guard ranges.count == 1 else {
    throw targetBoundActionError(
      ranges.isEmpty ? "No text range matched the requested selection" : "Multiple text ranges matched; add prefix or suffix",
      method: method,
      query: query,
      matchStatus: ranges.isEmpty ? "none" : "multiple",
      candidates: [candidate]
    )
  }
  var range = CFRange(location: ranges[0].location, length: ranges[0].length)
  guard let rangeValue = AXValueCreate(.cfRange, &range) else {
    throw targetBoundActionError("Could not encode AX selected text range", method: method, query: query)
  }
  let result = AXUIElementSetAttributeValue(
    element,
    kAXSelectedTextRangeAttribute as CFString,
    rangeValue
  )
  guard result == .success else {
    json([
      "ok": false,
      "method": method,
      "matchStatus": "unique",
      "matchedElement": candidate,
      "dispatched": false,
      "limitation": [
        "code": "ax-selected-text-range-unsupported",
        "message": "AXSelectedTextRange rejected the requested string range.",
      ],
    ])
    return
  }
  json([
    "ok": true,
    "method": method,
    "matchStatus": "unique",
    "matchedElement": candidate,
    "selectionType": selectionType,
    "range": ["location": range.location, "length": range.length],
    "dispatchMode": "target-bound-background",
    "dispatched": true,
  ])
}

func pressText(_ object: [String: Any]) throws {
  guard AXIsProcessTrusted() else {
    throw NativeCommandError("Accessibility permission is required before pressing AX elements")
  }
  guard let targetIdentifier = object["targetApp"] as? String else {
    throw NativeCommandError("pressText requires targetApp")
  }
  guard let text = object["text"] as? String, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
    throw NativeCommandError("pressText requires non-empty text")
  }
  guard let target = targetApplication(targetIdentifier) else {
    throw NativeCommandError("Target app \(targetIdentifier) is not running")
  }
  guard let targetWindowId = number(object["targetWindowId"]).map(Int.init) else {
    throw targetBoundActionError(
      "pressText requires an exact target window id",
      method: "accessibility-press",
      query: text
    )
  }
  guard let selection = preferredWindow(
    pid: target.processIdentifier,
    explicitWindowId: targetWindowId
  ), selection.summary["minimized"] as? Bool != true else {
    throw targetBoundActionError(
      "Explicit target window id \(targetWindowId) was unavailable or minimized; no fallback window was selected",
      method: "accessibility-press",
      query: text
    )
  }
  let window = selection.element
  let frontmost = resolvedFrontmostApplication()
  let targetVisibility = frontmost?.processIdentifier == target.processIdentifier ? "frontmost" : "background"
  let matched = matchingPressableElements(window: window, query: text, limit: 2)
  if matched.truncated {
    throw NativeCommandError("Pressable AX text match is ambiguous because traversal was truncated")
  }
  if matched.matches.isEmpty {
    throw NativeCommandError("No unique pressable AX element matched text: \(text)")
  }
  if matched.matches.count > 1 {
    throw NativeCommandError("Multiple pressable AX elements matched text: \(text)")
  }
  let (element, candidate) = matched.matches[0]
  let result = AXUIElementPerformAction(element, kAXPressAction as CFString)
  guard result == .success else {
    throw NativeCommandError("AX press failed: \(result.rawValue)")
  }
  json([
    "ok": true,
    "method": "accessibility-press",
    "targetVisibility": targetVisibility,
    "query": text,
    "matchStatus": "unique",
    "matchedElement": candidate,
    "dispatchMode": "target-bound-background",
    "dispatched": true,
  ])
}

func confirmText(_ object: [String: Any]) throws {
  guard AXIsProcessTrusted() else {
    throw NativeCommandError("Accessibility permission is required before confirming AX text")
  }
  guard let targetIdentifier = object["targetApp"] as? String else {
    throw NativeCommandError("confirmText requires targetApp")
  }
  guard let query = object["query"] as? String,
    !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
  else {
    throw NativeCommandError("confirmText requires a non-empty query")
  }
  guard let target = targetApplication(targetIdentifier) else {
    throw NativeCommandError("Target app \(targetIdentifier) is not running")
  }
  guard let targetWindowId = number(object["targetWindowId"]).map(Int.init) else {
    throw targetBoundActionError(
      "confirmText requires an exact target window id",
      method: "accessibility-confirm",
      query: query
    )
  }
  guard let selection = preferredWindow(
    pid: target.processIdentifier,
    explicitWindowId: targetWindowId
  ), selection.summary["minimized"] as? Bool != true else {
    throw targetBoundActionError(
      "Explicit target window id \(targetWindowId) was unavailable or minimized; no fallback window was selected",
      method: "accessibility-confirm",
      query: query
    )
  }
  let window = selection.element
  let matched = matchingWritableElements(window: window, query: query, limit: 2)
  if matched.truncated {
    throw NativeCommandError("Writable AX text match is ambiguous because traversal was truncated")
  }
  if matched.matches.isEmpty {
    throw NativeCommandError("No unique writable AX text element matched query: \(query)")
  }
  if matched.matches.count > 1 {
    throw NativeCommandError("Multiple writable AX text elements matched query: \(query)")
  }
  let (element, candidate) = matched.matches[0]
  let frontmost = resolvedFrontmostApplication()
  let targetVisibility = frontmost?.processIdentifier == target.processIdentifier ? "frontmost" : "background"
  guard axSupportsAction(element, kAXConfirmAction as String) else {
    json([
      "ok": false,
      "targetVisibility": targetVisibility,
      "limitation": [
        "code": "target-bound-action-unsupported",
        "message": "The matched text control does not expose AXConfirm, and no safe target-bound fallback is available.",
      ],
      "matchStatus": "unique",
      "matchedElement": candidate,
      "dispatched": false,
    ])
    return
  }
  let result = AXUIElementPerformAction(element, kAXConfirmAction as CFString)
  guard result == .success else {
    throw NativeCommandError("AX confirm failed: \(result.rawValue)")
  }
  json([
    "ok": true,
    "method": "accessibility-confirm",
    "targetVisibility": targetVisibility,
    "query": query,
    "matchStatus": "unique",
    "matchedElement": candidate,
    "dispatchMode": "target-bound-background",
    "dispatched": true,
  ])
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
  guard semaphore.wait(timeout: .now() + .seconds(5)) == .success else {
    throw NativeScreenshotError.unsupported(
      "Timed out while enumerating ScreenCaptureKit content; no screenshot side effect was committed"
    )
  }
  if let resolvedError = resolvedError {
    throw resolvedError
  }
  guard let resolvedContent = resolvedContent else {
    throw NativeScreenshotError.unsupported(
      "Screen Recording permission is required before observing the desktop"
    )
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
  guard semaphore.wait(timeout: .now() + .seconds(5)) == .success else {
    throw NativeScreenshotError.unsupported(
      "Timed out while capturing the screenshot; the request is safe to reconcile without retrying an input action"
    )
  }
  if let resolvedError = resolvedError {
    throw resolvedError
  }
  guard let resolvedImage = resolvedImage else {
    throw NativeScreenshotError.unsupported(
      "Screen Recording permission is required before observing the desktop"
    )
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
    throw NativeScreenshotError.unsupported("No display is available for screenshot")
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
    throw NativeScreenshotError.unsupported("Failed to create screenshot canvas")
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
    throw NativeScreenshotError.unsupported("Failed to combine display screenshots")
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
      throw NativeScreenshotError.unsupported("Window is no longer available for screenshot")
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
    throw NativeScreenshotError.unsupported("No display is available for screenshot")
  }
  return try captureDisplayImage(display, rect: rect)
}

func captureScreenshot(_ object: [String: Any]) throws {
  guard let tmpDir = object["tmpDir"] as? String, !tmpDir.isEmpty else {
    throw NativeCommandError("Screenshot requires tmpDir")
  }
  let bounds = object["bounds"] as? [String: Any]
  let image: CGImage
  do {
    image = try captureImage(bounds: bounds)
  } catch NativeScreenshotError.unsupported(let message) {
    throw NativeCommandError(message)
  } catch let captureError {
    throw NativeCommandError(
      "Screen Recording permission is required before observing the desktop: \(captureError.localizedDescription)"
    )
  }
  let bitmap = NSBitmapImageRep(cgImage: image)
  guard let data = bitmap.representation(using: .png, properties: [:]) else {
    throw NativeCommandError("Failed to encode screenshot as PNG")
  }
  let file = URL(fileURLWithPath: tmpDir)
    .appendingPathComponent("morpheus-computer-use-\(UUID().uuidString).png")
  do {
    try data.write(to: file, options: .atomic)
  } catch let writeError {
    throw NativeCommandError("Failed to write screenshot: \(writeError.localizedDescription)")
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
let maxMcpScreenshotBytes = 12 * 1024 * 1024
let computerUseOverlaySocketEnvironment = "MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH"
let maxMcpPointerPathItems = 48
let mcpAgentCursorMoveSamples = 10
let mcpTargetCapabilityTtlMs: Int64 = 60_000
let maxMcpBatchActions = 16
let maxMcpTargetRefBytes = 4_096
let mcpTargetRefPrefix = "cua-target-v1."

struct McpTargetCapability {
  let processIdentifier: pid_t
  let processStartedAtMs: Int64
  let bundleIdentifier: String
  let windowId: Int
  let geometry: [String: Any]
  let issuedAtMs: Int64
  let expiresAtMs: Int64
}

final class McpComputerUseRuntimeState {
  let coordinator = McpTransactionCoordinator()
}

final class McpTransactionCoordinator {
  private let lock = NSLock()
  private let foregroundLock = NSLock()
  private var targetLocks: [String: NSLock] = [:]

  private func targetLock(_ key: String) -> NSLock {
    lock.lock()
    defer { lock.unlock() }
    if let existing = targetLocks[key] {
      return existing
    }
    let created = NSLock()
    targetLocks[key] = created
    return created
  }

  func withTransaction<T>(
    targetKey: String,
    requiresForeground: Bool,
    _ body: () throws -> T
  ) rethrows -> T {
    if requiresForeground {
      foregroundLock.lock()
    }
    let exactTargetLock = targetLock(targetKey)
    exactTargetLock.lock()
    defer {
      exactTargetLock.unlock()
      if requiresForeground {
        foregroundLock.unlock()
      }
    }
    return try body()
  }
}

func mcpWindowLifecycleObserverCallback(
  _ observer: AXObserver,
  _ element: AXUIElement,
  _ notification: CFString,
  _ refcon: UnsafeMutableRawPointer?
) {
  guard let refcon = refcon else {
    return
  }
  let binding = Unmanaged<McpWindowLifecycleBinding>
    .fromOpaque(refcon)
    .takeUnretainedValue()
  binding.handle(element: element, notification: notification as String)
}

enum McpWindowLifecycleOutcome: Equatable {
  case visible
  case hidden
  case unavailable
  case stale
}

final class McpWindowLifecycleBinding {
  let ownerId: String
  let ownerLease: Int
  let pid: pid_t
  let targetWindowId: Int
  private let element: AXUIElement
  private let lock = NSLock()
  private let ready = DispatchSemaphore(value: 0)
  private let stopped = DispatchGroup()
  private var active = true
  private var observer: AXObserver?
  private var runLoop: CFRunLoop?
  private var cursorOffset: [String: Double]
  private var status: String
  private var revision: UInt64 = 0

  init?(
    ownerId: String,
    ownerLease: Int,
    pid: pid_t,
    targetWindowId: Int,
    element: AXUIElement,
    cursorOffset: [String: Double],
    status: String
  ) {
    self.ownerId = ownerId
    self.ownerLease = ownerLease
    self.pid = pid
    self.targetWindowId = targetWindowId
    self.element = element
    self.cursorOffset = cursorOffset
    self.status = status
    stopped.enter()
    let thread = Thread { [self] in
      run()
    }
    thread.name = "Computer Use exact-window lifecycle"
    thread.start()
    if ready.wait(timeout: .now() + .seconds(1)) == .timedOut {
      stop()
      return nil
    }
    lock.lock()
    let started = observer != nil && active
    lock.unlock()
    if !started {
      stop()
      return nil
    }
  }

  deinit {
    stop()
  }

  func matches(
    ownerId: String,
    ownerLease: Int?,
    pid: pid_t,
    targetWindowId: Int
  ) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return active &&
      self.ownerId == ownerId &&
      self.ownerLease == ownerLease &&
      self.pid == pid &&
      self.targetWindowId == targetWindowId
  }

  func update(cursorOffset: [String: Double], status: String) {
    lock.lock()
    if active {
      self.cursorOffset = cursorOffset
      self.status = status
      revision &+= 1
    }
    lock.unlock()
  }

  func stop() {
    lock.lock()
    active = false
    let currentRunLoop = runLoop
    lock.unlock()
    if let currentRunLoop = currentRunLoop {
      CFRunLoopStop(currentRunLoop)
      CFRunLoopWakeUp(currentRunLoop)
    }
    _ = stopped.wait(timeout: .now() + .seconds(1))
  }

  func handle(element: AXUIElement, notification: String) {
    guard CFEqual(self.element, element) else {
      return
    }
    switch notification {
    case kAXWindowMiniaturizedNotification,
      kAXWindowDeminiaturizedNotification,
      kAXWindowMovedNotification,
      kAXWindowResizedNotification:
      reconcileCurrentWindow(event: notification)
    case kAXUIElementDestroyedNotification:
      guard requestStop() else { return }
      _ = mcpOverlayRequest([
        "type": "destroy",
        "payload": [
          "ownerId": ownerId,
          "ownerLease": ownerLease,
          "lifecycleEvent": "target-window-destroyed",
        ],
      ])
    default:
      return
    }
  }

  private func run() {
    var createdObserver: AXObserver?
    var registered: [CFString] = []
    var sourceAdded = false
    defer {
      if let createdObserver = createdObserver {
        for notification in registered {
          AXObserverRemoveNotification(createdObserver, element, notification)
        }
        if sourceAdded {
          CFRunLoopRemoveSource(
            CFRunLoopGetCurrent(),
            AXObserverGetRunLoopSource(createdObserver),
            .defaultMode
          )
        }
      }
      lock.lock()
      observer = nil
      runLoop = nil
      lock.unlock()
      stopped.leave()
    }
    let createResult = AXObserverCreate(
      pid,
      mcpWindowLifecycleObserverCallback,
      &createdObserver
    )
    guard createResult == .success, let createdObserver = createdObserver else {
      ready.signal()
      return
    }
    let notifications = [
      kAXWindowMiniaturizedNotification,
      kAXWindowDeminiaturizedNotification,
      kAXWindowMovedNotification,
      kAXWindowResizedNotification,
      kAXUIElementDestroyedNotification,
    ]
    let refcon = Unmanaged.passUnretained(self).toOpaque()
    for notification in notifications {
      if AXObserverAddNotification(
        createdObserver,
        element,
        notification as CFString,
        refcon
      ) == .success {
        registered.append(notification as CFString)
      }
    }
    guard registered.count == notifications.count else {
      ready.signal()
      return
    }
    let currentRunLoop = CFRunLoopGetCurrent()
    lock.lock()
    if active {
      observer = createdObserver
      runLoop = currentRunLoop
    }
    let shouldRun = active
    lock.unlock()
    guard shouldRun else {
      ready.signal()
      return
    }
    CFRunLoopAddSource(
      currentRunLoop,
      AXObserverGetRunLoopSource(createdObserver),
      .defaultMode
    )
    sourceAdded = true
    ready.signal()
    CFRunLoopRun()
  }

  private func snapshot() -> (
    offset: [String: Double],
    status: String,
    revision: UInt64
  )? {
    lock.lock()
    defer { lock.unlock() }
    guard active else {
      return nil
    }
    return (cursorOffset, status, revision)
  }

  private func requestStop() -> Bool {
    lock.lock()
    guard active else {
      lock.unlock()
      return false
    }
    active = false
    let currentRunLoop = runLoop
    lock.unlock()
    if let currentRunLoop = currentRunLoop {
      CFRunLoopStop(currentRunLoop)
      CFRunLoopWakeUp(currentRunLoop)
    }
    return true
  }

  @discardableResult
  func reconcileCurrentWindow(event: String) -> McpWindowLifecycleOutcome {
    guard let snapshot = snapshot() else {
      return .stale
    }
    let minimized = axBool(element, kAXMinimizedAttribute) == true
    let bounds = axRect(element)
    let resolvedWindowId = windowIdentifier(
      pid: pid,
      summary: windowSummary(element, pid: pid)
    )
    lock.lock()
    guard active && revision == snapshot.revision else {
      lock.unlock()
      return .stale
    }
    defer { lock.unlock() }
    if minimized {
      _ = mcpOverlayRequest([
        "type": "update",
        "payload": [
          "ownerId": ownerId,
          "ownerLease": ownerLease,
          "targetVisibility": "hidden",
          "status": snapshot.status,
          "lifecycleEvent": "target-window-miniaturized",
        ],
      ])
      return .hidden
    }
    let exactWindowIsAvailable =
      resolvedWindowId == targetWindowId ||
      event == kAXWindowDeminiaturizedNotification
    guard let bounds = bounds,
      exactWindowIsAvailable
    else {
      _ = mcpOverlayRequest([
        "type": "destroy",
        "payload": [
          "ownerId": ownerId,
          "ownerLease": ownerLease,
          "lifecycleEvent": "target-window-unavailable",
        ],
      ])
      return .unavailable
    }
    let point: [String: Double] = [
      "x": bounds["x"]! + (snapshot.offset["x"] ?? 0),
      "y": bounds["y"]! + (snapshot.offset["y"] ?? 0),
    ]
    let response = mcpOverlayRequest([
      "type": "update",
      "payload": [
        "ownerId": ownerId,
        "ownerLease": ownerLease,
        "agentCursor": point,
        "durationMs": 0,
        "pathSamples": [],
        "pointerPath": [],
        "status": snapshot.status,
        "targetBounds": bounds,
        "targetWindowId": targetWindowId,
        "targetVisibility": "window-bound",
        "lifecycleEvent": event,
      ],
    ])
    return response["visible"] as? Bool == true ? .visible : .unavailable
  }

}

final class McpComputerUseSession {
  let id: String
  var bindingToken: String?
  var bindingIdentity: [String: Any]?
  var touchedAtMs: Int64
  var overlayOwnerId: String
  var overlayOwnerLease: Int?
  var targetApp: String?
  var targetPid: pid_t?
  var targetWindowId: Int?
  var includeScreenshotData: Bool
  var includePerception: Bool
  var perceptionLimit: Int
  var axDetail: String
  var planOnly: Bool
  var status: String = "idle"
  var sequence: Int = 0
  var observation: [String: Any]?
  var trace: [[String: Any]] = []
  var policy: [String: Any]?
  var error: [String: Any]?
  var hasActiveLease = false
  var agentCursor: [String: Double]?
  var cursorEstablished = false
  var cursorEstablishedByAction = false
  var cursorSource: String?
  var cursorNeedsInitialization = true
  var cursorTargetWindowId: Int?
  var cursorWindowOffset: [String: Double]?
  var pointerPath: [[String: Any]] = []
  var windowLifecycleBinding: McpWindowLifecycleBinding?
  var overlay: [String: Any] = [
    "mode": "target-bound",
    "visible": false,
    "reason": "No visual proof has been published.",
  ]
  let createdAtMs: Int64
  var updatedAtMs: Int64

  init(id: String, args: [String: Any]) {
    self.id = id
    self.overlayOwnerId = "\(id):\(UUID().uuidString)"
    self.overlayOwnerLease = nil
    self.targetApp = args["app"] as? String
    self.targetPid = number(args["pid"]).map(pid_t.init)
    self.targetWindowId = number(args["windowId"]).map(Int.init)
    self.includeScreenshotData = (args["includeScreenshotData"] as? Bool) == true
    self.includePerception = (args["includePerception"] as? Bool) ?? true
    self.perceptionLimit = boundedMcpInt(args["perceptionLimit"], fallback: 40, min: 0, max: 80)
    self.axDetail = args["axDetail"] as? String == "full" ? "full" : "bounded"
    self.planOnly = (args["planOnly"] as? Bool) == true
    self.createdAtMs = nowUnixTimestampMs()
    self.updatedAtMs = self.createdAtMs
    self.touchedAtMs = self.createdAtMs
  }

  func updateOptions(_ args: [String: Any]) {
    let previousTargetApp = targetApp
    let previousTargetPid = targetPid
    let previousTargetWindowId = targetWindowId
    if let app = args["app"] as? String {
      targetApp = app
    }
    if let pid = number(args["pid"]) {
      targetPid = pid_t(pid)
    }
    if let windowId = number(args["windowId"]) {
      targetWindowId = Int(windowId)
    }
    includeScreenshotData = args["includeScreenshotData"] as? Bool == true
    includePerception = (args["includePerception"] as? Bool) ?? includePerception
    perceptionLimit = boundedMcpInt(args["perceptionLimit"], fallback: perceptionLimit, min: 0, max: 80)
    if let detail = args["axDetail"] as? String {
      axDetail = detail == "full" ? "full" : "bounded"
    }
    if let planOnlyValue = args["planOnly"] as? Bool {
      planOnly = planOnlyValue
    }
    if targetApp != previousTargetApp ||
      targetPid != previousTargetPid ||
      targetWindowId != previousTargetWindowId {
      mcpRotateOverlayOwner(self)
      agentCursor = nil
      cursorEstablished = false
      cursorEstablishedByAction = false
      cursorSource = nil
      cursorTargetWindowId = nil
      cursorWindowOffset = nil
      pointerPath.removeAll()
      cursorNeedsInitialization = true
    }
  }

  func state() -> [String: Any] {
    [
      "id": id,
      "status": status,
      "sequence": sequence,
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
      "agentCursor": agentCursor as Any,
      "cursor": agentCursor as Any,
      "cursorEstablished": cursorEstablished,
      "cursorEstablishedByAction": cursorEstablishedByAction,
      "cursorSource": cursorSource as Any,
      "cursorTargetWindowId": cursorTargetWindowId as Any,
      "cursorWindowOffset": cursorWindowOffset as Any,
      "pointerPath": pointerPath,
      "limitations": observation?["limitations"] ?? [],
      "overlay": overlay,
      "trace": trace,
      "pendingAction": NSNull(),
      "policy": policy as Any,
      "error": error as Any,
      "resolution": observation?["resolution"] ?? NSNull(),
    ]
  }
}

func mcpOverlaySocketPath() -> String? {
  guard
    let raw = ProcessInfo.processInfo.environment[computerUseOverlaySocketEnvironment],
    raw.hasPrefix("/")
  else {
    return nil
  }
  return raw
}

func mcpOverlayRequest(_ message: [String: Any]) -> [String: Any] {
  guard let socketPath = mcpOverlaySocketPath() else {
    return [
      "available": false,
      "visible": false,
      "reason": "Computer Use overlay bridge is unavailable for this session.",
    ]
  }
  var parentStat = stat()
  let parentPath = URL(fileURLWithPath: socketPath).deletingLastPathComponent().path
  guard lstat(parentPath, &parentStat) == 0,
    (parentStat.st_mode & S_IFMT) == S_IFDIR,
    parentStat.st_uid == getuid(),
    (parentStat.st_mode & 0o077) == 0
  else {
    return [
      "available": false,
      "visible": false,
      "reason": "Computer Use overlay bridge parent is not private and user-owned.",
    ]
  }
  var socketStat = stat()
  guard lstat(socketPath, &socketStat) == 0,
    (socketStat.st_mode & S_IFMT) == S_IFSOCK,
    socketStat.st_uid == getuid()
  else {
    return [
      "available": false,
      "visible": false,
      "reason": "Computer Use overlay bridge socket is unavailable or not user-owned.",
    ]
  }
  let client = socket(AF_UNIX, SOCK_STREAM, 0)
  guard client >= 0 else {
    return ["available": false, "visible": false, "reason": "Could not create overlay bridge socket."]
  }
  defer { close(client) }
  let deadline = socketDeadline()
  guard connectUnixSocket(client, path: socketPath, deadline: deadline) else {
    return [
      "available": false,
      "visible": false,
      "reason": "Could not connect to Computer Use overlay bridge.",
    ]
  }
  var request = message
  request["id"] = UUID().uuidString
  guard let data = try? JSONSerialization.data(
    withJSONObject: mcpJsonValue(request),
    options: []
  ) else {
    return ["available": false, "visible": false, "reason": "Could not encode overlay update."]
  }
  var framed = data
  framed.append(10)
  guard writeAll(framed, to: client, deadline: deadline),
    let line = readServiceLine(from: client, deadline: deadline),
    let responseData = line.data(using: .utf8),
    let response = try? JSONSerialization.jsonObject(with: responseData) as? [String: Any]
  else {
    return ["available": false, "visible": false, "reason": "Overlay bridge did not return a response."]
  }
  guard response["ok"] as? Bool == true else {
    return [
      "available": false,
      "visible": false,
      "code": response["code"] as Any,
      "reason": response["error"] ?? "Overlay bridge rejected the update.",
    ]
  }
  return response
}

func mcpScopeBridgeRequest(
  operation: String,
  arguments: [String: Any]
) throws -> [String: Any] {
  let response = mcpOverlayRequest([
    "type": "scope",
    "operation": operation,
    "arguments": arguments,
  ])
  guard response["available"] as? Bool != false else {
    throw McpServerError(
      code: number(response["code"]).map(Int.init) ?? -32010,
      message: response["reason"] as? String ??
        "Computer Use scope controller is unavailable"
    )
  }
  var result = response
  result.removeValue(forKey: "id")
  return formatMcpToolResult(result)
}

func mcpPoint(_ value: Any?) -> [String: Double]? {
  guard
    let point = value as? [String: Any],
    let x = number(point["x"]),
    let y = number(point["y"])
  else {
    return nil
  }
  return ["x": x, "y": y]
}

func mcpTargetWindowBounds(_ observation: [String: Any]?) -> [String: Any]? {
  guard
    let targetApp = observation?["targetApp"] as? [String: Any],
    let window = targetApp["window"] as? [String: Any]
  else {
    return nil
  }
  return mcpWindowBounds(window)
}

func mcpTargetWindowOverlayContext(
  _ observation: [String: Any]?
) -> [String: Any]? {
  guard let targetApp = observation?["targetApp"] as? [String: Any],
    let window = targetApp["window"] as? [String: Any],
    window["minimized"] as? Bool != true,
    let windowId = number(window["windowId"] ?? window["id"]).map(Int.init),
    windowId > 0,
    let bounds = mcpWindowBounds(window)
  else {
    return nil
  }
  return [
    "targetWindowId": windowId,
    "targetBounds": bounds,
  ]
}

func mcpAgentCursorPath(
  from origin: [String: Double],
  to destination: [String: Double],
  source: String
) -> [[String: Any]] {
  let steps = max(2, mcpAgentCursorMoveSamples)
  let startedAt = nowUnixTimestampMs()
  return (0..<steps).map { index in
    let progress = Double(index + 1) / Double(steps)
    return [
      "x": (origin["x"] ?? 0) + ((destination["x"] ?? 0) - (origin["x"] ?? 0)) * progress,
      "y": (origin["y"] ?? 0) + ((destination["y"] ?? 0) - (origin["y"] ?? 0)) * progress,
      "atMs": startedAt + Int64(index * 18),
      "source": source,
    ]
  }
}

func mcpPublishOverlay(
  _ session: McpComputerUseSession,
  point: [String: Double]?,
  actionType: String?,
  actionState: String,
  method: String?,
  error: String? = nil,
  recordMovement: Bool = true
) -> [String: Any] {
  guard let point = point else {
    return session.overlay
  }
  let origin = session.agentCursor ??
    mcpPoint(session.observation?["systemCursor"] ?? session.observation?["cursor"]) ??
    point
  let path = recordMovement
    ? mcpAgentCursorPath(from: origin, to: point, source: actionType ?? "action")
    : []
  session.agentCursor = point
  session.cursorEstablished = true
  if recordMovement {
    session.cursorEstablishedByAction = true
    session.cursorSource = "action"
  } else if session.cursorSource == nil {
    session.cursorSource = "session-start"
  }
  if recordMovement {
    session.pointerPath.append(contentsOf: path)
    if session.pointerPath.count > maxMcpPointerPathItems {
      session.pointerPath.removeFirst(session.pointerPath.count - maxMcpPointerPathItems)
    }
  }
  if let targetApp = session.observation?["targetApp"] as? [String: Any],
    let window = targetApp["window"] as? [String: Any],
    let windowId = number(window["windowId"] ?? window["id"]).map(Int.init),
    let bounds = mcpWindowBounds(window),
    let x = number(bounds["x"]),
    let y = number(bounds["y"]) {
    session.cursorTargetWindowId = windowId
    session.cursorWindowOffset = [
      "x": (point["x"] ?? 0) - x,
      "y": (point["y"] ?? 0) - y,
    ]
  }
  guard let targetContext = mcpTargetWindowOverlayContext(session.observation) else {
    session.overlay = [
      "mode": "target-bound",
      "visible": false,
      "state": actionState,
      "publication": "window-hidden",
      "reason": "Agent cursor overlay is hidden because the resolved target window is unavailable or minimized.",
    ]
    mcpClaimHiddenOverlay(session)
    return session.overlay
  }
  let proof: [String: Any] = [
    "version": "computer-use-visual-proof-v1",
    "action": actionType as Any,
    "state": actionState,
    "method": method as Any,
    "targetVisibility": session.observation?["targetVisibility"] ?? "unknown",
    "logicalMovement": "completed",
    "overlayPublication": "window-bound",
    "nativeDispatch": actionState == "target" || actionState == "press" ||
      actionState == "text-target" || actionState == "confirm"
      ? "pending"
      : actionState == "success" ? "completed" : "failed",
    "systemCursorMoved": false,
    "error": error as Any,
  ]
  mcpPrepareWindowLifecycleOwner(
    session,
    targetWindowId: Int(number(targetContext["targetWindowId"]) ?? -1)
  )
  var response: [String: Any] = [:]
  for attempt in 0...1 {
    response = mcpOverlayRequest([
      "type": "update",
      "payload": [
        "ownerId": session.overlayOwnerId,
        "agentCursor": point,
        "durationMs": recordMovement ? 180 : 0,
        "pathSamples": path,
        "pointerPath": session.pointerPath,
        "status": actionState,
        "targetBounds": targetContext["targetBounds"] as Any,
        "targetWindowId": targetContext["targetWindowId"] as Any,
        "targetVisibility": session.observation?["targetVisibility"] ?? "unknown",
        "visualProof": proof,
        "label": [
          "app": session.targetApp as Any,
          "action": actionType as Any,
          "state": actionState,
        ],
      ],
    ])
    if response["superseded"] as? Bool != true &&
      response["ignored"] as? Bool != true {
      break
    }
    guard attempt == 0 else {
      session.overlay = [
        "mode": "target-bound",
        "visible": false,
        "publication": "superseded",
        "reason": response["reason"] ?? "Overlay publication was superseded by another session.",
      ]
      session.overlayOwnerLease = nil
      return session.overlay
    }
    mcpRotateOverlayOwner(session)
  }
  session.overlayOwnerLease = number(response["ownerLease"]).map(Int.init)
  let visible = response["visible"] as? Bool ?? response["available"] as? Bool ?? false
  var publishedOverlay: [String: Any] = [
    "mode": "target-bound",
    "visible": visible,
    "state": actionState,
    "publication": visible ? "window-bound" : "failed",
    "ownerId": session.overlayOwnerId,
    "reason": visible ? NSNull() : response["reason"] ?? "Overlay update was unavailable.",
  ]
  if visible,
    let hostPid = number(response["hostProcessIdentifier"]).map(Int.init),
    let hostWindowId = number(response["hostWindowId"]).map(Int.init),
    hostPid > 0,
    hostWindowId > 0 {
    publishedOverlay["hostProcessIdentifier"] = hostPid
    publishedOverlay["hostWindowId"] = hostWindowId
  }
  session.overlay = publishedOverlay
  if visible {
    let bindingOutcome = mcpBindWindowLifecycle(
      session,
      point: point,
      status: actionState,
      targetWindowId: Int(number(targetContext["targetWindowId"]) ?? -1)
    )
    switch bindingOutcome {
    case .visible:
      break
    case .hidden:
      session.overlay = [
        "mode": "target-bound",
        "visible": false,
        "state": actionState,
        "publication": "window-hidden",
        "ownerId": session.overlayOwnerId,
        "reason": "Agent cursor overlay is hidden because the target window is minimized.",
      ]
    case .unavailable, .stale:
      session.overlay = [
        "mode": "target-bound",
        "visible": false,
        "state": actionState,
        "publication": "binding-failed",
        "ownerId": session.overlayOwnerId,
        "reason": "Agent cursor overlay could not observe the exact target window.",
      ]
    }
  }
  return session.overlay
}

func mcpPrepareWindowLifecycleOwner(
  _ session: McpComputerUseSession,
  targetWindowId: Int
) {
  guard let binding = session.windowLifecycleBinding,
    let targetApp = session.observation?["targetApp"] as? [String: Any],
    let pidValue = number(targetApp["processIdentifier"]).map(Int32.init),
    !binding.matches(
      ownerId: session.overlayOwnerId,
      ownerLease: session.overlayOwnerLease,
      pid: pidValue,
      targetWindowId: targetWindowId
    )
  else {
    return
  }
  mcpRotateOverlayOwner(session)
}

func mcpRotateOverlayOwner(_ session: McpComputerUseSession) {
  session.windowLifecycleBinding?.stop()
  session.windowLifecycleBinding = nil
  session.overlayOwnerId = "\(session.id):\(UUID().uuidString)"
  session.overlayOwnerLease = nil
}

func mcpTerminalizeWindowLifecycle(
  _ session: McpComputerUseSession,
  lifecycleEvent: String
) {
  let retiredOwnerId = session.overlayOwnerId
  let retiredOwnerLease = session.overlayOwnerLease
  mcpRotateOverlayOwner(session)
  var payload: [String: Any] = [
    "ownerId": retiredOwnerId,
    "lifecycleEvent": lifecycleEvent,
  ]
  if let retiredOwnerLease = retiredOwnerLease {
    payload["ownerLease"] = retiredOwnerLease
  }
  _ = mcpOverlayRequest([
    "type": "destroy",
    "payload": payload,
  ])
}

func mcpBindWindowLifecycle(
  _ session: McpComputerUseSession,
  point: [String: Double],
  status: String,
  targetWindowId: Int
) -> McpWindowLifecycleOutcome {
  guard targetWindowId > 0,
    let ownerLease = session.overlayOwnerLease,
    let targetApp = session.observation?["targetApp"] as? [String: Any],
    let pidValue = number(targetApp["processIdentifier"]).map(Int32.init),
    let window = targetApp["window"] as? [String: Any],
    let bounds = mcpWindowBounds(window),
    let boundsX = number(bounds["x"]),
    let boundsY = number(bounds["y"]),
    let selected = preferredWindow(
      pid: pidValue,
      explicitWindowId: targetWindowId
    ),
    Int(number(selected.summary["windowId"]) ?? -1) == targetWindowId
  else {
    let retiredOwnerId = session.overlayOwnerId
    let retiredOwnerLease = session.overlayOwnerLease
    mcpRotateOverlayOwner(session)
    var payload: [String: Any] = [
      "ownerId": retiredOwnerId,
      "lifecycleEvent": "target-window-binding-unavailable",
    ]
    if let retiredOwnerLease = retiredOwnerLease {
      payload["ownerLease"] = retiredOwnerLease
    }
    _ = mcpOverlayRequest([
      "type": "destroy",
      "payload": payload,
    ])
    return .unavailable
  }
  let offset: [String: Double] = [
    "x": (point["x"] ?? 0) - boundsX,
    "y": (point["y"] ?? 0) - boundsY,
  ]
  if let binding = session.windowLifecycleBinding,
    binding.matches(
      ownerId: session.overlayOwnerId,
      ownerLease: session.overlayOwnerLease,
      pid: pidValue,
      targetWindowId: targetWindowId
  ) {
    binding.update(cursorOffset: offset, status: status)
    let outcome = binding.reconcileCurrentWindow(
      event: "target-window-binding-updated"
    )
    if outcome == .unavailable || outcome == .stale {
      mcpTerminalizeWindowLifecycle(
        session,
        lifecycleEvent: "target-window-binding-unavailable"
      )
    }
    return outcome
  }
  session.windowLifecycleBinding?.stop()
  guard let binding = McpWindowLifecycleBinding(
    ownerId: session.overlayOwnerId,
    ownerLease: ownerLease,
    pid: pidValue,
    targetWindowId: targetWindowId,
    element: selected.element,
    cursorOffset: offset,
    status: status
  ) else {
    mcpTerminalizeWindowLifecycle(
      session,
      lifecycleEvent: "target-window-binding-unavailable"
    )
    return .unavailable
  }
  session.windowLifecycleBinding = binding
  let outcome = binding.reconcileCurrentWindow(
    event: "target-window-binding-ready"
  )
  if outcome == .unavailable || outcome == .stale {
    mcpTerminalizeWindowLifecycle(
      session,
      lifecycleEvent: "target-window-binding-unavailable"
    )
  }
  return outcome
}

func mcpClaimHiddenOverlay(_ session: McpComputerUseSession) {
  let response = mcpOverlayRequest([
    "type": "update",
    "payload": [
      "ownerId": session.overlayOwnerId,
      "agentCursor": session.agentCursor as Any,
      "targetVisibility": "hidden",
      "status": session.overlay["state"] ?? session.status,
      "visualProof": NSNull(),
    ],
  ])
  session.overlayOwnerLease = number(response["ownerLease"]).map(Int.init)
}

func mcpDestroyOverlay(
  _ session: McpComputerUseSession,
  clearLogicalCursor: Bool = true
) {
  var payload: [String: Any] = [:]
  let retiredOwnerId = session.overlayOwnerId
  let retiredOwnerLease = session.overlayOwnerLease
  mcpRotateOverlayOwner(session)
  payload["ownerId"] = retiredOwnerId
  if let retiredOwnerLease = retiredOwnerLease {
    payload["ownerLease"] = retiredOwnerLease
  }
  _ = mcpOverlayRequest(["type": "destroy", "payload": payload])
  if clearLogicalCursor {
    session.agentCursor = nil
    session.cursorEstablished = false
    session.cursorEstablishedByAction = false
    session.cursorSource = nil
    session.cursorTargetWindowId = nil
    session.cursorWindowOffset = nil
    session.pointerPath.removeAll()
  }
  session.overlay = [
    "mode": "target-bound",
    "visible": false,
    "state": "stopped",
    "reason": "Agent cursor overlay is stopped.",
  ]
}

func mcpCurrentWindowGeometry(
  pid: pid_t,
  windowId: Int
) -> [String: Any]? {
  mcpWindowServerWindows(pid: pid).first {
    number($0["windowId"]).map(Int.init) == windowId
  }?["bounds"] as? [String: Any]
}

func mcpTargetRefBase64UrlEncode(_ data: Data) -> String {
  data.base64EncodedString()
    .replacingOccurrences(of: "+", with: "-")
    .replacingOccurrences(of: "/", with: "_")
    .replacingOccurrences(of: "=", with: "")
}

func mcpTargetRefBase64UrlDecode(_ value: String) -> Data? {
  guard value.count <= maxMcpTargetRefBytes else {
    return nil
  }
  var base64 = value
    .replacingOccurrences(of: "-", with: "+")
    .replacingOccurrences(of: "_", with: "/")
  let remainder = base64.count % 4
  if remainder != 0 {
    base64 += String(repeating: "=", count: 4 - remainder)
  }
  return Data(base64Encoded: base64, options: [])
}

func mcpEncodeTargetRef(_ capability: McpTargetCapability) throws -> String {
  let (ttlMs, ttlOverflow) = capability.expiresAtMs.subtractingReportingOverflow(
    capability.issuedAtMs
  )
  guard capability.processIdentifier > 0,
    capability.processStartedAtMs > 0,
    !capability.bundleIdentifier.isEmpty,
    capability.bundleIdentifier.utf8.count <= 255,
    capability.bundleIdentifier.range(
      of: #"^[A-Za-z0-9.-]+$"#,
      options: .regularExpression
    ) != nil,
    capability.windowId > 0,
    capability.issuedAtMs > 0,
    capability.expiresAtMs > 0,
    !ttlOverflow,
    ttlMs == mcpTargetCapabilityTtlMs,
    Set(capability.geometry.keys) == Set(["x", "y", "width", "height"])
  else {
    throw McpServerError(code: -32602, message: "Computer Use targetRef payload is invalid")
  }
  _ = try mcpTargetRefCoordinate(capability.geometry["x"], field: "geometry.x")
  _ = try mcpTargetRefCoordinate(capability.geometry["y"], field: "geometry.y")
  _ = try mcpTargetRefCoordinate(
    capability.geometry["width"],
    field: "geometry.width",
    positive: true
  )
  _ = try mcpTargetRefCoordinate(
    capability.geometry["height"],
    field: "geometry.height",
    positive: true
  )
  let payload: [String: Any] = [
    "version": 1,
    "pid": Int(capability.processIdentifier),
    "processStartedAtMs": capability.processStartedAtMs,
    "bundleIdentifier": capability.bundleIdentifier,
    "windowId": capability.windowId,
    "geometry": capability.geometry,
    "issuedAtMs": capability.issuedAtMs,
    "expiresAtMs": capability.expiresAtMs,
  ]
  let data = try JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys])
  let token = mcpTargetRefPrefix + mcpTargetRefBase64UrlEncode(data)
  guard data.count <= maxMcpTargetRefBytes,
    token.utf8.count <= maxMcpTargetRefBytes else {
    throw McpServerError(code: -32602, message: "Computer Use targetRef payload is too large")
  }
  return token
}

func mcpTargetRefInteger(_ value: Any?, field: String) throws -> Int64 {
  guard let number = value as? NSNumber,
    CFGetTypeID(number) != CFBooleanGetTypeID(),
    let exact = Int64(number.stringValue)
  else {
    throw McpServerError(code: -32602, message: "Malformed Computer Use targetRef: invalid \(field)")
  }
  return exact
}

func mcpTargetRefCoordinate(
  _ value: Any?,
  field: String,
  positive: Bool = false
) throws -> Double {
  guard let number = value as? NSNumber,
    CFGetTypeID(number) != CFBooleanGetTypeID()
  else {
    throw McpServerError(code: -32602, message: "Malformed Computer Use targetRef: invalid \(field)")
  }
  let double = number.doubleValue
  guard double.isFinite, abs(double) <= 1_000_000,
    !positive || double > 0 else {
    throw McpServerError(code: -32602, message: "Malformed Computer Use targetRef: invalid \(field)")
  }
  return double
}

func mcpDecodeTargetRef(
  _ token: String,
  nowMs: Int64 = nowUnixTimestampMs()
) throws -> McpTargetCapability {
  guard token.utf8.count <= maxMcpTargetRefBytes,
    token.hasPrefix(mcpTargetRefPrefix),
    let data = mcpTargetRefBase64UrlDecode(String(token.dropFirst(mcpTargetRefPrefix.count))),
    data.count <= maxMcpTargetRefBytes,
    let payload = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
    Set(payload.keys) == Set([
      "version", "pid", "processStartedAtMs", "bundleIdentifier",
      "windowId", "geometry", "issuedAtMs", "expiresAtMs",
    ])
  else {
    throw McpServerError(code: -32602, message: "Malformed Computer Use targetRef")
  }
  let version = try mcpTargetRefInteger(payload["version"], field: "version")
  let rawPid = try mcpTargetRefInteger(payload["pid"], field: "pid")
  let processStartedAtMs = try mcpTargetRefInteger(
    payload["processStartedAtMs"],
    field: "processStartedAtMs"
  )
  let rawWindowId = try mcpTargetRefInteger(payload["windowId"], field: "windowId")
  let issuedAtMs = try mcpTargetRefInteger(payload["issuedAtMs"], field: "issuedAtMs")
  let expiresAtMs = try mcpTargetRefInteger(payload["expiresAtMs"], field: "expiresAtMs")
  let (ttlMs, ttlOverflow) = expiresAtMs.subtractingReportingOverflow(issuedAtMs)
  guard version == 1,
    rawPid > 0, rawPid <= Int64(Int32.max),
    processStartedAtMs > 0,
    rawWindowId > 0, rawWindowId <= Int64(Int.max),
    let bundleIdentifier = payload["bundleIdentifier"] as? String,
    !bundleIdentifier.isEmpty, bundleIdentifier.utf8.count <= 255,
    bundleIdentifier.range(of: #"^[A-Za-z0-9.-]+$"#, options: .regularExpression) != nil,
    let rawGeometry = payload["geometry"] as? [String: Any],
    Set(rawGeometry.keys) == Set(["x", "y", "width", "height"]),
    issuedAtMs > 0, expiresAtMs > 0,
    !ttlOverflow, ttlMs == mcpTargetCapabilityTtlMs,
    issuedAtMs <= nowMs + 5_000
  else {
    throw McpServerError(code: -32602, message: "Malformed Computer Use targetRef")
  }
  if expiresAtMs < nowMs {
    throw McpServerError(code: -32602, message: "Expired Computer Use targetRef")
  }
  let geometry: [String: Any] = [
    "x": try mcpTargetRefCoordinate(rawGeometry["x"], field: "geometry.x"),
    "y": try mcpTargetRefCoordinate(rawGeometry["y"], field: "geometry.y"),
    "width": try mcpTargetRefCoordinate(rawGeometry["width"], field: "geometry.width", positive: true),
    "height": try mcpTargetRefCoordinate(rawGeometry["height"], field: "geometry.height", positive: true),
  ]
  return McpTargetCapability(
    processIdentifier: pid_t(rawPid),
    processStartedAtMs: processStartedAtMs,
    bundleIdentifier: bundleIdentifier,
    windowId: Int(rawWindowId),
    geometry: geometry,
    issuedAtMs: issuedAtMs,
    expiresAtMs: expiresAtMs
  )
}

func mcpRequireTargetCapability(_ token: String) throws -> McpTargetCapability {
  let capability = try mcpDecodeTargetRef(token)
  guard let app = liveRunningApplications().first(where: {
    $0.processIdentifier == capability.processIdentifier &&
      $0.bundleIdentifier == capability.bundleIdentifier
  }) else {
    throw McpServerError(code: -32602, message: "Computer Use target process was replaced")
  }
  guard mcpProcessStartedAtMs(app) == capability.processStartedAtMs else {
    throw McpServerError(code: -32602, message: "Computer Use target process was replaced")
  }
  guard let geometry = mcpCurrentWindowGeometry(
    pid: capability.processIdentifier,
    windowId: capability.windowId
  ) else {
    throw McpServerError(code: -32602, message: "Computer Use target window changed")
  }
  guard mcpJsonObjectsEqual(geometry, capability.geometry) else {
    throw McpServerError(code: -32602, message: "Computer Use target window geometry changed")
  }
  return capability
}

func mcpBoundSession(
  targetRef: String,
  target: McpTargetCapability,
  reason: String
) throws -> McpComputerUseSession {
  let session = McpComputerUseSession(
    id: "target-\(UUID().uuidString)",
    args: [
      "app": target.bundleIdentifier,
      "pid": Int(target.processIdentifier),
      "windowId": target.windowId,
      "includeScreenshotData": !AXIsProcessTrusted(),
      "includePerception": true,
      "perceptionLimit": 80,
      "axDetail": "bounded",
    ]
  )
  guard observeMcpSession(session, reason: reason) else {
    mcpDestroyOverlay(session)
    throw McpServerError(
      code: -32602,
      message: "Computer Use target window changed while resolving targetRef"
    )
  }
  guard let observedIdentity = mcpExactBindingIdentity(session.observation),
    number(observedIdentity["processIdentifier"]).map(pid_t.init) ==
      target.processIdentifier,
    observedIdentity["bundleIdentifier"] as? String == target.bundleIdentifier,
    number(observedIdentity["windowId"]).map(Int.init) == target.windowId
  else {
    mcpDestroyOverlay(session)
    throw McpServerError(
      code: -32602,
      message: "Computer Use target window changed while resolving targetRef"
    )
  }
  session.bindingToken = targetRef
  session.bindingIdentity = observedIdentity
  try mcpValidateTargetBinding(target, session: session)
  return session
}

func mcpObserveCapability(
  _ args: [String: Any]
) throws -> [String: Any] {
  let targetRef = try mcpRequiredString(args["targetRef"], "targetRef")
  let target = try mcpRequireTargetCapability(targetRef)
  let session = try mcpBoundSession(
    targetRef: targetRef,
    target: target,
    reason: "target-observe"
  )
  defer { mcpDestroyOverlay(session) }
  let app = liveRunningApplications().first {
    $0.processIdentifier == target.processIdentifier
  }
  var result: [String: Any] = [
    "ok": true,
    "tool": "computer.observe",
    "status": "completed",
    "target": [
      "name": app?.localizedName as Any,
      "bundleIdentifier": target.bundleIdentifier,
      "processIdentifier": Int(target.processIdentifier),
      "processStartedAtMs": target.processStartedAtMs as Any,
      "windowId": target.windowId,
      "bounds": target.geometry,
    ],
    "observation": session.observation as Any,
    "permissions": mcpPermissions(from: session.observation),
  ]
  if let query = args["query"] as? String,
    !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
    result["query"] = query
    result["matches"] = mcpFindText(
      query: query,
      maxMatches: boundedMcpInt(args["maxMatches"], fallback: 20, min: 1, max: 20),
      session: session
    )
  }
  return formatMcpToolResult(
    result,
    includeImageContent: session.includeScreenshotData
  )
}

func mcpObserveExactFive(_ args: [String: Any]) throws -> [String: Any] {
  let targetRef = args["targetRef"] as? String
  let scopeRef = args["scopeRef"] as? String
  guard (targetRef == nil) != (scopeRef == nil) else {
    throw McpServerError(
      code: -32602,
      message: "Exactly one of targetRef or scopeRef is required"
    )
  }
  if scopeRef != nil {
    return try mcpScopeBridgeRequest(operation: "observe", arguments: args)
  }
  return try mcpObserveCapability(args)
}

func mcpActions(
  _ args: [String: Any],
  allowComponentRefSelector: Bool = false
) throws -> [[String: Any]] {
  let single = args["action"] as? [String: Any]
  let batch = args["actions"] as? [[String: Any]]
  guard (single == nil) != (batch == nil) else {
    throw McpServerError(
      code: -32602,
      message: "Exactly one of action or actions is required"
    )
  }
  let actions = single.map { [$0] } ?? batch ?? []
  guard !actions.isEmpty else {
    throw McpServerError(code: -32602, message: "actions must not be empty")
  }
  guard actions.count <= maxMcpBatchActions else {
    throw McpServerError(
      code: -32602,
      message: "actions exceeds the maximum batch size of \(maxMcpBatchActions)"
    )
  }
  for action in actions {
    guard action["elementIndex"] == nil else {
      throw McpServerError(
        code: -32602,
        message: "elementIndex is not supported; use a stable query selector or coordinates"
      )
    }
    var validationAction = action
    if allowComponentRefSelector,
      action["componentRef"] is String,
      action["query"] == nil {
      validationAction["query"] = "__component_ref__"
    }
    _ = try normalizeMcpAction(validationAction)
  }
  return actions
}

func mcpActCapability(
  _ args: [String: Any],
  state: McpComputerUseRuntimeState
) throws -> [String: Any] {
  let targetRef = try mcpRequiredString(args["targetRef"], "targetRef")
  let actions = try mcpActions(args)
  let target = try mcpRequireTargetCapability(targetRef)
  let session = try mcpBoundSession(
    targetRef: targetRef,
    target: target,
    reason: "target-act-initial"
  )
  defer { mcpDestroyOverlay(session) }
  let preparedActions = try actions.map {
    try mcpPrepareBoundAction(
      $0,
      target: target,
      session: session
    )
  }
  let needsForegroundLease = actions.contains { action in
    guard let type = action["type"] as? String else { return false }
    return type == "click" ||
      ["type", "typeText", "key", "pressKey", "hotkey"].contains(type)
  }
  guard let targetPid = number(
    session.bindingIdentity?["processIdentifier"]
  ).map(Int.init),
    let targetWindowId = number(
      session.bindingIdentity?["windowId"]
    ).map(Int.init) else {
    throw McpServerError(code: -32602, message: "Observation target identity is incomplete")
  }
  let targetKey = "\(targetPid):\(targetWindowId)"
  return try state.coordinator.withTransaction(
    targetKey: targetKey,
    requiresForeground: needsForegroundLease
  ) {
    try mcpValidateTargetBinding(target, session: session)
    let source = needsForegroundLease ? foregroundSourceLease() : nil
  var steps: [[String: Any]] = []
  var failedIndex: Int?
  var stopReason = "completed"
  for (index, prepared) in preparedActions.enumerated() {
    var step: [String: Any]
    do {
      step = try mcpRunAction(
        prepared.0,
        session: session,
        bindingGuard: prepared.1,
        postActionVisualMode: "auto",
        foregroundSource: source,
        restoreForegroundAtEnd: false
      )
    } catch {
      step = [
        "ok": false,
        "tool": "computer.act",
        "action": traceMcpAction(prepared.0),
        "status": "failed",
        "error": "\(error)",
        "evidence": [
          "dispatchAttempted": false,
          "dispatched": false,
          "retrySafe": true,
        ],
      ]
    }
    step["index"] = index
    steps.append(step)
    let status = step["status"] as? String ?? "failed"
    if status != "completed" {
      failedIndex = index
      stopReason = status
      break
    }
  }
  let restoration: [String: Any]
  if needsForegroundLease {
    restoration = restoreSourceAfterBoundAction(
      original: source,
      targetPid: pid_t(targetPid),
      targetWindowId: targetWindowId
    )
  } else {
    restoration = [
      "status": "skipped",
      "reason": needsForegroundLease
        ? "target-identity-unavailable"
        : "foreground-lease-not-required",
    ]
  }
  if actions.count == 1, let single = steps.first {
    var result = single
    result["foregroundRestoration"] = restoration
    result["targetRef"] = targetRef
    return formatMcpToolResult(
      result,
      includeImageContent:
        (result["postActionVisual"] as? [String: Any])?["status"] as? String ==
          "captured"
    )
  }
  return formatMcpToolResult([
    "ok": failedIndex == nil,
    "tool": "computer.act",
    "status": failedIndex == nil ? "completed" : "stopped",
    "targetRef": targetRef,
    "steps": steps,
    "summary": [
      "requestedCount": actions.count,
      "completedCount": steps.filter {
        $0["status"] as? String == "completed"
      }.count,
      "failedIndex": failedIndex as Any,
      "stopReason": stopReason,
    ],
    "foregroundRestoration": restoration,
    "atomic": false,
    "externalSideEffectsRolledBack": false,
  ])
  }
}

func handleMcpMessageV2(
  _ message: [String: Any],
  state: McpComputerUseRuntimeState
) throws -> [String: Any]? {
  switch message["method"] as? String {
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
    switch name {
    case "computer.inventory":
      let inventory = mcpInventory(args)
      return formatMcpToolResult([
        "ok": true,
        "tool": name,
        "status": "completed",
        "permissions": mcpPermissions(from: inventory),
        "inventory": inventory,
      ])
    case "computer.observe":
      return try mcpObserveExactFive(args)
    case "computer.start":
      return try mcpScopeBridgeRequest(operation: "start", arguments: args)
    case "computer.act":
      guard args["targetRef"] == nil, args["scopeRef"] is String else {
        throw McpServerError(
          code: -32602,
          message: "computer.act requires scopeRef; targetRef is not supported"
        )
      }
      _ = try scopeRequiredRef(args)
      _ = try mcpActions(args, allowComponentRefSelector: true)
      return try mcpScopeBridgeRequest(operation: "act", arguments: args)
    case "computer.stop":
      _ = try scopeRequiredRef(args)
      return try mcpScopeBridgeRequest(operation: "stop", arguments: args)
    default:
      throw McpServerError(
        code: -32601,
        message: "Unsupported Computer Use MCP tool: \(name)"
      )
    }
  case "notifications/initialized":
    return nil
  default:
    throw McpServerError(code: -32601, message: "Unsupported method")
  }
}

func runMcpServer() {
  let state = McpComputerUseRuntimeState()
  let requests = DispatchGroup()
  let requestQueue = DispatchQueue(
    label: "morpheus.computer-use.mcp-requests",
    attributes: .concurrent
  )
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
      _ = try? handleMcpMessageV2(message, state: state)
      continue
    }
    let requestId = message["id"] ?? NSNull()
    requests.enter()
    requestQueue.async {
      defer { requests.leave() }
      do {
        let result = try handleMcpMessageV2(message, state: state)
        writeMcpResponse(["jsonrpc": "2.0", "id": requestId, "result": result ?? NSNull()])
      } catch let error as McpServerError {
        writeMcpResponse(["jsonrpc": "2.0", "id": requestId, "error": mcpError(error.code, error.message)])
      } catch {
        writeMcpResponse(["jsonrpc": "2.0", "id": requestId, "error": mcpError(-32000, "\(error)")])
      }
    }
  }
  requests.wait()
}

struct McpServerError: Error {
  let code: Int
  let message: String
}

func mcpExactBindingIdentity(_ observation: [String: Any]?) -> [String: Any]? {
  guard let targetApp = observation?["targetApp"] as? [String: Any],
    let pid = number(targetApp["processIdentifier"]).map(Int.init), pid > 0,
    let bundle = targetApp["bundleIdentifier"] as? String, !bundle.isEmpty,
    let window = targetApp["window"] as? [String: Any],
    window["minimized"] as? Bool != true,
    let windowId = number(window["windowId"] ?? window["id"]).map(Int.init), windowId > 0
  else {
    return nil
  }
  return [
    "processIdentifier": pid,
    "bundleIdentifier": bundle,
    "name": targetApp["name"] as Any,
    "windowId": windowId,
    "window": window,
  ]
}

func mcpBindingIdentityMatches(_ left: [String: Any]?, _ right: [String: Any]?) -> Bool {
  guard let left = left, let right = right else {
    return false
  }
  return number(left["processIdentifier"]).map(Int.init) == number(right["processIdentifier"]).map(Int.init) &&
    left["bundleIdentifier"] as? String == right["bundleIdentifier"] as? String &&
    number(left["windowId"]).map(Int.init) == number(right["windowId"]).map(Int.init)
}

func mcpWindowGeometry(_ identity: [String: Any]?) -> [String: Any]? {
  guard let window = identity?["window"] as? [String: Any] else {
    return nil
  }
  return mcpWindowBounds(window)
}

func mcpBindingFact(_ session: McpComputerUseSession) -> [String: Any]? {
  guard let token = session.bindingToken, let identity = session.bindingIdentity else {
    return nil
  }
  return [
    "token": token,
    "application": [
      "processIdentifier": identity["processIdentifier"] as Any,
      "identifier": identity["bundleIdentifier"] as Any,
      "name": identity["name"] as Any,
    ],
    "window": [
      "id": identity["windowId"] as Any,
      "geometry": mcpWindowGeometry(identity) as Any,
    ],
  ]
}

func mcpPrepareBoundAction(
  _ action: [String: Any],
  target: McpTargetCapability,
  session: McpComputerUseSession
) throws -> ([String: Any], [String: Any]) {
  var guardFact: [String: Any] = ["binding": session.bindingIdentity as Any]
  let geometry = target.geometry
  guard
    let width = number(geometry["width"]), width > 0,
    let height = number(geometry["height"]), height > 0,
    number(geometry["x"]) != nil, number(geometry["y"]) != nil else {
    throw McpServerError(
      code: -32602,
      message: "Computer Use targetRef requires complete exact-window geometry"
    )
  }
  guardFact["geometry"] = geometry
  guardFact["requireGeometry"] = true
  guardFact["processStartedAtMs"] = target.processStartedAtMs
  guardFact["expiresAtMs"] = target.expiresAtMs
  return (action, guardFact)
}

func mcpElementPropertyFingerprint(
  _ element: [String: Any],
  windowGeometry: [String: Any]
) -> [String: Any]? {
  guard let bounds = element["bounds"] as? [String: Any],
    let elementX = number(bounds["x"]), let elementY = number(bounds["y"]),
    let width = number(bounds["width"]), let height = number(bounds["height"]),
    let windowX = number(windowGeometry["x"]), let windowY = number(windowGeometry["y"])
  else {
    return nil
  }
  func normalized(_ value: Any?) -> String? {
    normalizedAccessibilityText(value as? String)
  }
  return [
    "role": boundedText(element["role"] as? String, 64) as Any,
    "subrole": boundedText(element["subrole"] as? String, 64) as Any,
    "title": normalized(element["title"]) as Any,
    "value": normalized(element["value"]) as Any,
    "description": normalized(element["description"]) as Any,
    "writable": element["writable"] as? Bool == true,
    "pressable": element["pressable"] as? Bool == true,
    "relativeBounds": [
      "x": ((elementX - windowX) * 100).rounded() / 100,
      "y": ((elementY - windowY) * 100).rounded() / 100,
      "width": width,
      "height": height,
    ],
  ]
}

func mcpJsonObjectsEqual(_ left: [String: Any], _ right: [String: Any]) -> Bool {
  guard JSONSerialization.isValidJSONObject(left),
    JSONSerialization.isValidJSONObject(right),
    let leftData = try? JSONSerialization.data(withJSONObject: left, options: [.sortedKeys]),
    let rightData = try? JSONSerialization.data(withJSONObject: right, options: [.sortedKeys])
  else {
    return false
  }
  return leftData == rightData
}

func mcpValidateTargetBinding(
  _ target: McpTargetCapability,
  session: McpComputerUseSession
) throws {
  guard target.expiresAtMs >= nowUnixTimestampMs() else {
    throw McpServerError(code: -32602, message: "Expired Computer Use targetRef")
  }
  guard let app = liveRunningApplications().first(where: {
    $0.processIdentifier == target.processIdentifier &&
      $0.bundleIdentifier == target.bundleIdentifier
  }),
    mcpProcessStartedAtMs(app) == target.processStartedAtMs else {
    throw McpServerError(code: -32602, message: "Computer Use target process was replaced")
  }
  let currentIdentity = mcpExactBindingIdentity(session.observation)
  guard mcpBindingIdentityMatches(currentIdentity, session.bindingIdentity) else {
    throw McpServerError(code: -32602, message: "Computer Use target window changed")
  }
  guard let currentGeometry = mcpWindowGeometry(currentIdentity),
    mcpJsonObjectsEqual(target.geometry, currentGeometry) else {
    throw McpServerError(code: -32602, message: "Computer Use target window geometry changed")
  }
}

func mcpValidateBindingGuard(
  _ bindingGuard: [String: Any],
  session: McpComputerUseSession
) throws {
  guard let expiresAtMs = bindingGuard["expiresAtMs"] as? Int64,
    expiresAtMs >= nowUnixTimestampMs() else {
    throw McpServerError(code: -32602, message: "Expired Computer Use targetRef")
  }
  guard let expectedStartedAtMs = number(
    bindingGuard["processStartedAtMs"]
  ).map(Int64.init),
    let pid = number(
      session.bindingIdentity?["processIdentifier"]
    ).map(pid_t.init),
    let bundleIdentifier =
      session.bindingIdentity?["bundleIdentifier"] as? String,
    let app = liveRunningApplications().first(where: {
      $0.processIdentifier == pid &&
        $0.bundleIdentifier == bundleIdentifier
    }),
    mcpProcessStartedAtMs(app) == expectedStartedAtMs else {
    throw McpServerError(code: -32602, message: "Computer Use target process was replaced")
  }
  let currentIdentity = mcpExactBindingIdentity(session.observation)
  guard mcpBindingIdentityMatches(currentIdentity, session.bindingIdentity) else {
    throw McpServerError(
      code: -32602,
      message: "Computer Use binding is stale because the exact application/window identity changed"
    )
  }
  let currentGeometry = mcpWindowGeometry(currentIdentity)
  if bindingGuard["requireGeometry"] as? Bool == true {
    guard let expected = bindingGuard["geometry"] as? [String: Any],
      let current = currentGeometry,
      mcpJsonObjectsEqual(expected, current) else {
      throw McpServerError(
        code: -32602,
        message: "The exact target window geometry changed after the referenced observation"
      )
    }
  }
  if let expectedElement = bindingGuard["element"] as? [String: Any] {
    guard let geometry = currentGeometry,
      let expectedGeometry = bindingGuard["elementGeometry"] as? [String: Any] else {
      throw McpServerError(code: -32602, message: "Element reference requires window geometry")
    }
    guard let expectedFingerprint = mcpElementPropertyFingerprint(
      expectedElement,
      windowGeometry: expectedGeometry
    ) else {
      throw McpServerError(code: -32602, message: "Element reference is incomplete")
    }
    let perception = session.observation?["perception"] as? [String: Any]
    let candidates = (perception?["accessibilityElements"] as? [[String: Any]]) ?? []
    let matches = candidates.filter {
      guard let fingerprint = mcpElementPropertyFingerprint($0, windowGeometry: geometry) else {
        return false
      }
      return mcpJsonObjectsEqual(fingerprint, expectedFingerprint)
    }
    guard matches.count == 1 else {
      throw McpServerError(
        code: -32602,
        message: "The referenced Accessibility element is stale or ambiguous"
      )
    }
  }
}

@discardableResult
func observeMcpSession(_ session: McpComputerUseSession, reason: String) -> Bool {
  var request: [String: Any] = [
    "includePerception": session.includePerception,
    "perceptionLimit": session.perceptionLimit,
    "axDetail": session.axDetail,
  ]
  if let targetApp = session.targetApp {
    request["targetApp"] = targetApp
  }
  if let targetPid = session.targetPid {
    request["targetPid"] = Int(targetPid)
  }
  if let targetWindowId = session.targetWindowId {
    request["targetWindowId"] = targetWindowId
  }
  var result = runNativeCommandInProcess("observe", request)
  if session.includeScreenshotData {
    mcpAttachScreenshots(to: &result, includeScreenshotData: true)
  }
  let hadObservation = session.observation != nil
  session.sequence += 1
  if (result["ok"] as? Bool) == false {
    session.status = "error"
    session.error = [
      "phase": "observe",
      "message": result["error"] ?? "observe failed",
      "atMs": nowUnixTimestampMs(),
    ]
    session.updatedAtMs = nowUnixTimestampMs()
    return false
  }
  session.observation = result
  session.observation?["sequence"] = session.sequence
  session.observation?["reason"] = reason
  session.observation?["observedAtMs"] = nowUnixTimestampMs()
  session.status = "active"
  session.error = nil
  if session.targetApp == nil,
    let app = result["frontmostApp"] as? [String: Any] ?? result["activeApp"] as? [String: Any] {
    session.targetApp = app["bundleIdentifier"] as? String ?? app["name"] as? String
  }
  if session.targetWindowId == nil,
    let targetApp = result["targetApp"] as? [String: Any],
    let window = targetApp["window"] as? [String: Any],
    window["minimized"] as? Bool != true {
    session.targetWindowId = number(window["windowId"] ?? window["id"]).map(Int.init)
  }
  if !hadObservation || session.cursorNeedsInitialization {
    mcpInitializeSessionCursor(session)
  }
  session.updatedAtMs = nowUnixTimestampMs()
  mcpReconcileOverlayAfterObservation(session)
  return true
}

func mcpReconcileOverlayAfterObservation(_ session: McpComputerUseSession) {
  guard session.cursorEstablished, var point = session.agentCursor else {
    return
  }
  guard
    let targetApp = session.observation?["targetApp"] as? [String: Any],
    let window = targetApp["window"] as? [String: Any],
    let windowId = number(window["windowId"] ?? window["id"]).map(Int.init),
    let bounds = mcpWindowBounds(window),
    let boundsX = number(bounds["x"]),
    let boundsY = number(bounds["y"])
  else {
    mcpDestroyOverlay(session)
    session.agentCursor = nil
    session.cursorEstablished = false
    session.cursorEstablishedByAction = false
    session.cursorSource = nil
    session.cursorTargetWindowId = nil
    session.cursorWindowOffset = nil
    session.pointerPath.removeAll()
    return
  }
  if let anchoredWindowId = session.cursorTargetWindowId,
    anchoredWindowId != windowId {
    mcpDestroyOverlay(session)
    session.agentCursor = nil
    session.cursorEstablished = false
    session.cursorEstablishedByAction = false
    session.cursorSource = nil
    session.cursorTargetWindowId = nil
    session.cursorWindowOffset = nil
    session.pointerPath.removeAll()
    return
  }
  if let offset = session.cursorWindowOffset {
    point = [
      "x": boundsX + (offset["x"] ?? 0),
      "y": boundsY + (offset["y"] ?? 0),
    ]
    session.agentCursor = point
  }
  if window["minimized"] as? Bool == true {
    return
  }
  _ = mcpPublishOverlay(
    session,
    point: point,
    actionType: nil,
    actionState: session.overlay["state"] as? String ?? "active",
    method: session.cursorSource == "session-start"
      ? "session-start"
      : "session-reconcile",
    recordMovement: false
  )
}

func mcpInitializeSessionCursor(_ session: McpComputerUseSession) {
  guard
    session.cursorNeedsInitialization,
    let targetApp = session.observation?["targetApp"] as? [String: Any],
    let window = targetApp["window"] as? [String: Any],
    window["minimized"] as? Bool != true,
    let windowId = number(window["windowId"] ?? window["id"]).map(Int.init),
    let bounds = mcpWindowBounds(window),
    let x = number(bounds["x"]),
    let y = number(bounds["y"]),
    let width = number(bounds["width"]),
    let height = number(bounds["height"]),
    width > 0,
    height > 0
  else {
    return
  }
  let systemCursor = mcpPoint(
    session.observation?["systemCursor"] ?? session.observation?["cursor"]
  )
  let point: [String: Double]
  if let systemCursor = systemCursor,
    let cursorX = systemCursor["x"],
    let cursorY = systemCursor["y"],
    cursorX >= x,
    cursorX <= x + width,
    cursorY >= y,
    cursorY <= y + height {
    point = systemCursor
  } else {
    point = [
      "x": x + width / 2,
      "y": y + height / 2,
    ]
  }
  session.agentCursor = point
  session.cursorEstablished = true
  session.cursorEstablishedByAction = false
  session.cursorSource = "session-start"
  session.cursorTargetWindowId = windowId
  session.cursorWindowOffset = [
    "x": (point["x"] ?? x) - x,
    "y": (point["y"] ?? y) - y,
  ]
  session.cursorNeedsInitialization = false
}

func mcpRunAction(
  _ action: [String: Any],
  session: McpComputerUseSession,
  bindingGuard: [String: Any]? = nil,
  postActionVisualMode: String = "auto",
  foregroundSource: ForegroundSourceLease? = nil,
  restoreForegroundAtEnd: Bool = true,
  allowForegroundActivation: Bool = true
) throws -> [String: Any] {
  guard !session.hasActiveLease else {
    throw McpServerError(code: -32602, message: "Computer Use session is busy with an active action")
  }
  session.hasActiveLease = true
  defer { session.hasActiveLease = false }
  let normalized = try normalizeMcpAction(action)
  let actionType = normalized["type"] as? String ?? ""
  let requiresForegroundInput = scopeActionRequiresForeground(actionType)
  let foregroundLeaseEligible = bindingGuard != nil &&
    requiresForegroundInput && allowForegroundActivation
  var foregroundLeaseOriginal: ForegroundSourceLease?
  var foregroundLeaseTargetPid: pid_t?
  var foregroundLeaseTargetWindowId: Int?
  var foregroundLeaseActivation: [String: Any]?
  var foregroundLeaseRestoration: [String: Any]?
  let observationSucceeded = observeMcpSession(session, reason: "pre-action")
  let beforeObservation = session.observation
  var dispatchObservation = session.observation
  if !observationSucceeded {
    let reason = session.error?["message"] as? String ?? "Pre-action observation failed."
    let preActionObservationError = session.error
    let policy = mcpPolicy(
      kind: "observation-unavailable",
      risk: mcpRiskLevel(normalized),
      allowed: false,
      reason: reason,
      session: session
    )
    let evidence: [String: Any] = [
      "ok": false,
      "dispatchAttempted": false,
      "dispatched": false,
      "error": reason,
    ]
    session.policy = policy
    appendMcpTrace(
      session,
      action: traceMcpAction(normalized),
      policy: policy,
      evidence: evidence,
      status: "failed",
      error: reason,
      beforeObservation: beforeObservation,
      dispatchObservation: dispatchObservation,
      preserveSessionError: true,
      preActionObservationError: preActionObservationError
    )
    return [
      "ok": true,
      "tool": "computer.act",
      "action": traceMcpAction(normalized),
      "status": "failed",
      "policy": policy,
      "evidence": evidence,
      "audit": mcpAudit(
        session: session,
        status: "failed",
        evidence: evidence,
        beforeObservation: beforeObservation,
        dispatchObservation: dispatchObservation,
        preActionObservationError: preActionObservationError
      ),
      "preActionObservationError": preActionObservationError as Any,
      "error": reason,
      "permissions": mcpPermissions(from: session.observation),
      "state": session.state(),
    ]
  }
  if let bindingGuard = bindingGuard {
    try mcpValidateBindingGuard(bindingGuard, session: session)
  }
  let policy = mcpPolicyForAction(normalized, session: session)
  session.policy = policy
  if policy["allowed"] as? Bool != true {
    let blockedEvidence: Any = mcpBlockedEvidence(policy)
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
      "action": traceMcpAction(normalized),
      "status": "blocked",
      "policy": policy,
      "evidence": blockedEvidence,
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
  var status: String
  var errorMessage: String?
  var finalPolicy = policy
  do {
    if requiresForegroundInput && !allowForegroundActivation {
      guard let identity = session.bindingIdentity,
        let targetPid = number(identity["processIdentifier"]).map(pid_t.init),
        let targetWindowId = number(identity["windowId"]).map(Int.init),
        let target = liveRunningApplications().first(where: {
          $0.processIdentifier == targetPid
        }),
        exactForegroundRecipient(target: target, windowId: targetWindowId).ok
      else {
        throw McpServerError(
          code: -32013,
          message: "Foreground input lost exact-ready proof before dispatch"
        )
      }
    }
    if foregroundLeaseEligible {
      guard let identity = session.bindingIdentity,
        let targetPid = number(identity["processIdentifier"]).map(pid_t.init),
        let bundleIdentifier = identity["bundleIdentifier"] as? String,
        let targetWindowId = number(identity["windowId"]).map(Int.init),
        let targetProcessStartedAtMs = number(
          bindingGuard?["processStartedAtMs"]
        ).map(Int64.init),
        let geometry = bindingGuard?["geometry"] as? [String: Any],
        let expectedX = number(geometry["x"]),
        let expectedY = number(geometry["y"]),
        let expectedWidth = number(geometry["width"]),
        let expectedHeight = number(geometry["height"])
      else {
        throw McpServerError(
          code: -32602,
          message: "Foreground activation requires a fresh exact-window binding and geometry guard"
        )
      }
      foregroundLeaseOriginal = foregroundSource ?? foregroundSourceLease()
      foregroundLeaseTargetPid = targetPid
      foregroundLeaseTargetWindowId = targetWindowId
      let expectedGeometry = [
        "x": expectedX,
        "y": expectedY,
        "width": expectedWidth,
        "height": expectedHeight,
      ]
      let coordinateActionPoint = actionType == "click"
        ? mcpPoint(normalized).map {
          CGPoint(x: $0["x"] ?? 0, y: $0["y"] ?? 0)
        }
        : nil
      let activation = activateExactWindowForBoundAction(
        targetPid: targetPid,
        targetProcessStartedAtMs: targetProcessStartedAtMs,
        sourcePid: foregroundLeaseOriginal?.processIdentifier,
        bundleIdentifier: bundleIdentifier,
        windowId: targetWindowId,
        expectedGeometry: expectedGeometry,
        coordinateActionPoint: coordinateActionPoint,
        trustedOverlayPid: number(session.overlay["hostProcessIdentifier"]).map(pid_t.init),
        trustedOverlayWindowId: number(session.overlay["hostWindowId"]).map(Int.init)
      )
      foregroundLeaseActivation = activation.evidence
      guard activation.ok else {
        throw McpServerError(
          code: -32602,
          message: activation.evidence["message"] as? String ??
            "The bound exact window could not acquire a verified foreground lease"
        )
      }
      guard observeMcpSession(session, reason: "pre-dispatch-foreground") else {
        throw McpServerError(
          code: -32602,
          message: session.error?["message"] as? String ??
            "Foreground lease re-observation failed"
        )
      }
      dispatchObservation = session.observation
      try mcpValidateBindingGuard(bindingGuard ?? [:], session: session)
    } else if bindingGuard?["element"] != nil {
      guard observeMcpSession(session, reason: "pre-dispatch") else {
        throw McpServerError(
          code: -32602,
          message: session.error?["message"] as? String ?? "Pre-dispatch observation failed"
        )
      }
      dispatchObservation = session.observation
      try mcpValidateBindingGuard(bindingGuard ?? [:], session: session)
    }
    rawEvidence = try executeMcpAction(
      normalized,
      session: session,
      bindingGuard: bindingGuard
    )
    let evidenceObject = rawEvidence as? [String: Any]
    let limitation = evidenceObject?["limitation"] as? [String: Any]
    status = evidenceObject?["ok"] as? Bool == false ? "failed" : "completed"
    errorMessage = evidenceObject?["error"] as? String ??
      evidenceObject?["reason"] as? String ??
      limitation?["message"] as? String
    if evidenceObject?["dispatchMode"] as? String == "unsupported" &&
      evidenceObject?["dispatched"] as? Bool != true {
      status = "blocked"
      finalPolicy = mcpPolicy(
        kind: "target-bound-action-unsupported",
        risk: mcpRiskLevel(normalized),
        allowed: false,
        reason: errorMessage ?? "No safe target-bound implementation is available for this action.",
        session: session
      )
      session.policy = finalPolicy
    }
  } catch {
    let failureEvidence = mcpActivationFailureEvidence(
      error: "\(error)",
      activation: foregroundLeaseActivation
    )
    rawEvidence = failureEvidence
    let reconciliationRequired =
      failureEvidence["reconciliationRequired"] as? Bool == true
    status = reconciliationRequired ? "reconciliation-required" : "failed"
    errorMessage = "\(error)"
  }
  if foregroundLeaseActivation?["verified"] as? Bool == true {
    usleep(1_000_000)
  }
  let postObservationSucceeded = observeMcpSession(
    session,
    reason: foregroundLeaseActivation == nil
      ? "post-action"
      : "post-action-target-settle"
  )
  let postObservationError = postObservationSucceeded ? nil : session.error
  var evidence = mcpActionEvidence(rawEvidence, before: dispatchObservation)
  let postActionVisual = mcpPostActionVisualFeedback(
    mode: foregroundLeaseActivation == nil ? postActionVisualMode : "always",
    status: status,
    evidence: evidence,
    session: session,
    postObservationSucceeded: postObservationSucceeded
  )
  if restoreForegroundAtEnd,
    let targetPid = foregroundLeaseTargetPid,
    let targetWindowId = foregroundLeaseTargetWindowId {
    foregroundLeaseRestoration = restoreSourceAfterBoundAction(
      original: foregroundLeaseOriginal,
      targetPid: targetPid,
      targetWindowId: targetWindowId
    )
    if var evidenceObject = evidence as? [String: Any] {
      evidenceObject["foregroundLease"] = mcpForegroundLeaseEvidence(
        activation: foregroundLeaseActivation,
        restoration: foregroundLeaseRestoration,
        postTargetObservationCaptured: postObservationSucceeded
      )
      evidence = evidenceObject
    }
  }
  let visualPoint = mcpVisualPoint(action: normalized, evidence: evidence)
  if !postObservationSucceeded {
    evidence = mcpEvidenceWithVisualProof(
      evidence,
      action: normalized,
      overlay: session.overlay,
      proofStatus: status == "completed" ? "completed" : "failed",
      nativeDispatch:
        (evidence as? [String: Any])?["dispatched"] as? Bool == true
          ? "completed"
          : (evidence as? [String: Any])?["dispatchAttempted"] as? Bool == false
            ? "not-attempted"
            : "failed",
      error: errorMessage
    )
  } else if status == "completed" {
    let overlay = mcpPublishOverlay(
      session,
      point: visualPoint,
      actionType: normalized["type"] as? String,
      actionState: "success",
      method: (evidence as? [String: Any])?["method"] as? String,
      recordMovement: false
    )
    evidence = mcpEvidenceWithVisualProof(
      evidence,
      action: normalized,
      overlay: overlay,
      proofStatus: "completed",
      nativeDispatch: "completed"
    )
    if session.observation?["targetVisibility"] as? String == "frontmost",
      overlay["visible"] as? Bool != true {
      evidence = mcpEvidenceWithVisualProofFailure(
        evidence,
        action: normalized,
        overlay: overlay
      )
    }
  } else {
    let overlay = mcpPublishOverlay(
      session,
      point: visualPoint,
      actionType: normalized["type"] as? String,
      actionState: "failure",
      method: (evidence as? [String: Any])?["method"] as? String,
      error: errorMessage,
      recordMovement: false
    )
    evidence = mcpEvidenceWithVisualProof(
      evidence,
      action: normalized,
      overlay: overlay,
      proofStatus: "failed",
      nativeDispatch:
        (evidence as? [String: Any])?["dispatchAttempted"] as? Bool == false
          ? "not-attempted"
          : (evidence as? [String: Any])?["dispatched"] as? Bool == true
            ? "completed"
            : "failed",
      error: errorMessage
    )
  }
  appendMcpTrace(
    session,
    action: traceMcpAction(normalized),
    policy: finalPolicy,
    evidence: evidence,
    status: status,
    error: errorMessage,
    beforeObservation: beforeObservation,
    dispatchObservation: dispatchObservation,
    preserveSessionError: !postObservationSucceeded,
    postObservationError: postObservationError
  )
  return [
    "ok": true,
    "tool": "computer.act",
    "action": traceMcpAction(normalized),
    "status": status,
    "policy": finalPolicy,
    "evidence": evidence,
    "audit": mcpAudit(
      session: session,
      status: status,
      evidence: evidence,
      beforeObservation: beforeObservation,
      dispatchObservation: dispatchObservation,
      postObservationError: postObservationError
    ),
    "postActionVisual": postActionVisual,
    "postActionObservationError": postObservationError as Any,
    "error": errorMessage as Any,
    "permissions": mcpPermissions(from: session.observation),
    "state": session.state(),
  ]
}

func scopeActionRequiresForeground(_ actionType: String) -> Bool {
  Set([
    "click", "doubleClick", "rightClick", "scroll", "drag",
    "type", "typeText", "key", "pressKey", "hotkey", "paste",
  ]).contains(actionType)
}

func mcpPostActionVisualFeedback(
  mode: String,
  status: String,
  evidence: Any,
  session: McpComputerUseSession,
  postObservationSucceeded: Bool
) -> [String: Any] {
  let evidenceObject = evidence as? [String: Any]
  let executed = status == "completed" && evidenceObject?["dispatched"] as? Bool == true
  var feedback: [String: Any] = [
    "capturePhase": "post-action",
    "mode": mode,
    "executed": executed,
    "dispatch": evidenceObject?["dispatchMode"] ?? "none",
    "observationSequence": session.observation?["sequence"] ?? NSNull(),
    "stability": "immediate",
    "settled": false,
  ]
  func omitted(_ code: String, _ message: String) -> [String: Any] {
    var result = feedback
    result["status"] = "omitted"
    result["omission"] = ["code": code, "message": message]
    return result
  }
  guard mode != "never" else {
    return omitted("post-action-visual-disabled", "Post-action visual feedback was disabled for this action.")
  }
  guard executed else {
    return omitted("action-not-executed", "No post-action image was captured because native dispatch did not complete.")
  }
  guard postObservationSucceeded, var observation = session.observation else {
    return omitted("post-action-observation-unavailable", "The post-action observation was unavailable.")
  }
  let accessibilityElements =
    (observation["perception"] as? [String: Any])?["accessibilityElements"] as? [[String: Any]] ?? []
  if mode == "auto" && !accessibilityElements.isEmpty {
    return omitted("accessibility-content-available", "Post-action Accessibility content is available, so adaptive visual capture was not needed.")
  }
  guard let identity = mcpExactBindingIdentity(observation) else {
    return omitted("exact-target-window-unavailable", "The exact target application/window identity was unavailable after dispatch.")
  }
  if let bindingIdentity = session.bindingIdentity,
    !mcpBindingIdentityMatches(identity, bindingIdentity) {
    return omitted("exact-target-window-changed", "The bound application/window identity changed before post-action capture.")
  }
  guard
    let expectedWindowId = session.targetWindowId,
    number(identity["windowId"]).map(Int.init) == expectedWindowId,
    let bounds = mcpWindowGeometry(identity)
  else {
    return omitted("exact-target-window-changed", "The observed target window no longer matches the dispatched target.")
  }
  feedback["target"] = [
    "application": [
      "processIdentifier": identity["processIdentifier"] as Any,
      "identifier": identity["bundleIdentifier"] as Any,
    ],
    "window": [
      "id": expectedWindowId,
      "bounds": bounds,
      "geometryGeneration": session.sequence,
    ],
  ]
  var perception = observation["perception"] as? [String: Any] ?? [:]
  var windowCrop = perception["windowCrop"] as? [String: Any] ?? [
    "source": "target-window",
    "coordinateSpace": "screen",
    "bounds": bounds,
  ]
  if var existing = windowCrop["screenshot"] as? [String: Any],
    existing["dataUrl"] != nil {
    existing["capturePhase"] = "post-action"
    windowCrop["screenshot"] = existing
    perception["windowCrop"] = windowCrop
    observation["perception"] = perception
    session.observation = observation
    feedback["status"] = "captured"
    feedback["source"] = "existing-post-action-observation"
    return feedback
  }
  guard observation["screenRecordingGranted"] as? Bool == true else {
    return omitted("screen-recording-permission-required", "Screen Recording permission is required for post-action visual feedback.")
  }
  let capture = mcpCaptureScreenshot(
    bounds: ["windowId": expectedWindowId],
    includeScreenshotData: true
  )
  guard var screenshot = capture["screenshot"] as? [String: Any] else {
    var result = omitted("post-action-capture-failed", "The exact target-window post-action capture failed.")
    result["captureError"] = capture["error"] ?? "unknown"
    return result
  }
  screenshot["capturePhase"] = "post-action"
  windowCrop["bounds"] = bounds
  windowCrop["screenshot"] = screenshot
  perception["windowCrop"] = windowCrop
  observation["perception"] = perception
  session.observation = observation
  feedback["status"] = screenshot["dataUrl"] == nil ? "omitted" : "captured"
  feedback["source"] = "exact-target-window"
  if let omission = screenshot["imageContentOmitted"] {
    feedback["omission"] = omission
  }
  return feedback
}

func mcpEvidenceWithVisualProof(
  _ evidence: Any,
  action: [String: Any],
  overlay: [String: Any],
  proofStatus: String,
  nativeDispatch: String,
  error: String? = nil
) -> Any {
  var result = evidence as? [String: Any] ?? ["result": evidence]
  let targetVisibility = result["targetVisibility"] ?? "unknown"
  result["visualProof"] = [
    "version": "computer-use-visual-proof-v1",
    "visualization": "targetBound",
    "visualAction": action["type"] ?? "action",
    "method": "target-bound-overlay",
    "proofStatus": proofStatus,
    "logicalMovement": mcpVisualPoint(action: action, evidence: evidence) == nil
      ? "unavailable"
      : "completed",
    "overlayPublication": overlay["publication"] ??
      ((overlay["visible"] as? Bool == true) ? "window-bound" : "failed"),
    "nativeDispatch": nativeDispatch,
    "systemCursorMoved": false,
    "targetVisibility": targetVisibility,
    "backgroundDesktopOverlaySuppressed": false,
    "error": error as Any,
  ]
  return result
}

func mcpEvidenceWithVisualProofFailure(
  _ evidence: Any,
  action: [String: Any],
  overlay: [String: Any]
) -> Any {
  var result = evidence as? [String: Any] ?? ["result": evidence]
  result["visualProof"] = [
    "version": "computer-use-visual-proof-v1",
    "visualization": "targetBound",
    "visualAction": action["type"] ?? "action",
    "method": "target-bound-overlay",
    "proofStatus": "failed",
    "logicalMovement": "completed",
    "overlayPublication": "failed",
    "nativeDispatch": "completed",
    "systemCursorMoved": false,
    "targetVisibility": "frontmost",
    "error": overlay["reason"] ?? "Computer Use overlay was unavailable.",
  ]
  return result
}

func mcpVisualPoint(action: [String: Any], evidence: Any) -> [String: Double]? {
  if let evidence = evidence as? [String: Any] {
    if let point = mcpPoint(evidence["point"]) {
      return point
    }
    if let actionFact = evidence["actionFact"] as? [String: Any],
      let point = mcpPoint(actionFact["point"]) {
      return point
    }
    if let matched = evidence["matchedElement"] as? [String: Any] {
      if let point = mcpPoint(matched["point"] ?? matched["center"]) {
        return point
      }
      if let bounds = matched["bounds"] as? [String: Any],
        let x = number(bounds["x"]),
        let y = number(bounds["y"]),
        let width = number(bounds["width"]),
        let height = number(bounds["height"]) {
        return ["x": x + width / 2, "y": y + height / 2]
      }
    }
  }
  guard let x = number(action["x"]), let y = number(action["y"]) else {
    return nil
  }
  return ["x": x, "y": y]
}

func mcpIsUnsupportedTargetBoundAction(_ action: [String: Any]) -> Bool {
  let type = action["type"] as? String ?? ""
  return [
    "doubleClick", "rightClick", "scroll", "drag",
  ].contains(type)
}

func mcpBlockedEvidence(_ policy: [String: Any]) -> Any {
  let kind = policy["kind"] as? String ?? "blocked"
  var evidence: [String: Any] = [
    "ok": false,
    "dispatchAttempted": false,
    "dispatched": false,
    "policyKind": kind,
  ]
  if kind == "target-bound-action-unsupported" {
    evidence["dispatchMode"] = "unsupported"
    evidence["limitation"] = [
      "code": "target-bound-action-unsupported",
      "message": policy["reason"] as Any,
    ]
  }
  return evidence
}

func mcpActionEvidence(
  _ rawEvidence: Any,
  before: [String: Any]?
) -> Any {
  guard var evidence = rawEvidence as? [String: Any] else {
    return rawEvidence
  }
  evidence["targetVisibility"] = before?["targetVisibility"] ?? "unknown"
  return evidence
}

func mcpForegroundLeaseEvidence(
  activation: [String: Any]?,
  restoration: [String: Any]?,
  postTargetObservationCaptured: Bool
) -> [String: Any] {
  var evidence: [String: Any] = [
    "settleWindowMs": 1_000,
    "postTargetObservationCaptured": postTargetObservationCaptured,
    "businessConsumptionAcknowledged": false,
  ]
  if let activation {
    evidence["activation"] = activation
  }
  if let restoration {
    evidence["restoration"] = restoration
  }
  return evidence
}

func mcpActivationFailureEvidence(
  error: String,
  activation: [String: Any]?
) -> [String: Any] {
  let reconciliationRequired =
    activation?["reconciliationRequired"] as? Bool == true
  var evidence: [String: Any] = [
    "ok": false,
    "dispatchAttempted": false,
    "dispatched": false,
    "error": error,
    "retrySafe": reconciliationRequired ? false :
      (activation?["retrySafe"] as? Bool ?? true),
    "reconciliationRequired": reconciliationRequired,
  ]
  if let activation {
    evidence["foregroundLease"] = [
      "activation": activation,
    ]
  }
  return evidence
}

func executeMcpAction(
  _ action: [String: Any],
  session: McpComputerUseSession,
  bindingGuard: [String: Any]? = nil
) throws -> Any {
  let type = action["type"] as? String ?? ""
  switch type {
  case "move":
    let point: [String: Double] = [
      "x": number(action["x"]) ?? 0,
      "y": number(action["y"]) ?? 0,
    ]
    let overlay = mcpPublishOverlay(
      session,
      point: point,
      actionType: type,
      actionState: "target",
      method: "agent-cursor"
    )
    return ["ok": true, "method": "agent-cursor", "point": point, "visualProof": overlay]
  case "click":
    guard let targetApp = session.targetApp, let point = mcpPoint(action) else {
      return ["ok": false, "reason": "click requires an exact target", "dispatched": false]
    }
    mcpMoveSemanticCursorBeforeDispatch(
      session,
      point: point,
      actionType: type,
      actionState: "press",
      method: "accessibility-coordinate-action"
    )
    var nativeAction: [String: Any] = [
      "targetApp": targetApp,
      "x": point["x"] as Any,
      "y": point["y"] as Any,
    ]
    let observedWindowId = number(
      mcpTargetWindowOverlayContext(session.observation)?["targetWindowId"]
    ).map(Int.init)
    if let targetWindowId = session.targetWindowId ?? observedWindowId {
      nativeAction["targetWindowId"] = targetWindowId
    }
    if let identity = session.bindingIdentity,
      let targetPid = number(identity["processIdentifier"]).map(Int.init) {
      nativeAction["targetPid"] = targetPid
      var dispatchGuard: [String: Any] = [
        "processIdentifier": targetPid,
        "bundleIdentifier": identity["bundleIdentifier"] as Any,
        "windowId": identity["windowId"] as Any,
      ]
      if bindingGuard?["requireGeometry"] as? Bool == true {
        dispatchGuard["requireGeometry"] = true
        dispatchGuard["geometry"] = bindingGuard?["geometry"]
      }
      if let overlayPid = number(session.overlay["hostProcessIdentifier"]).map(Int.init),
        let overlayWindowId = number(session.overlay["hostWindowId"]).map(Int.init) {
        dispatchGuard["trustedOverlayPid"] = overlayPid
        dispatchGuard["trustedOverlayWindowId"] = overlayWindowId
      }
      nativeAction["dispatchGuard"] = dispatchGuard
    }
    return runNativeCommandInProcess("click", nativeAction)
  case "doubleClick", "rightClick", "scroll", "drag":
    var nativeAction = action
    nativeAction["targetApp"] = session.targetApp as Any
    nativeAction["targetWindowId"] = session.targetWindowId as Any
    return runNativeCommandInProcess(type, nativeAction)
  case "type", "typeText", "key", "pressKey", "hotkey", "paste":
    guard let targetApp = session.targetApp,
      let targetWindowId = session.targetWindowId else {
      return [
        "ok": false,
        "dispatchMode": "unsupported",
        "dispatched": false,
        "limitation": [
          "code": "target-window-unavailable",
          "message": "Keyboard dispatch requires an exact target app and window.",
        ],
      ]
    }
    var nativeAction = action
    nativeAction["type"] = type
    nativeAction["targetApp"] = targetApp
    nativeAction["targetWindowId"] = targetWindowId
    if let targetAppFact = session.observation?["targetApp"] as? [String: Any],
      let targetPid = number(targetAppFact["processIdentifier"]).map(Int.init) {
      nativeAction["targetPid"] = targetPid
    }
    if let targetAppFact = session.observation?["targetApp"] as? [String: Any],
      let targetPid = number(
        session.bindingIdentity?["processIdentifier"] ??
          targetAppFact["processIdentifier"]
      ).map(Int.init),
      let bundleIdentifier =
        session.bindingIdentity?["bundleIdentifier"] as? String ??
        targetAppFact["bundleIdentifier"] as? String,
      let geometry =
        bindingGuard?["geometry"] as? [String: Any] ??
        mcpTargetWindowOverlayContext(session.observation)?["targetBounds"]
          as? [String: Any] {
      var dispatchGuard: [String: Any] = [
        "processIdentifier": targetPid,
        "bundleIdentifier": bundleIdentifier,
        "windowId": targetWindowId,
        "requireGeometry": true,
        "geometry": geometry,
      ]
      if let overlayPid = number(session.overlay["hostProcessIdentifier"]).map(Int.init),
        let overlayWindowId = number(session.overlay["hostWindowId"]).map(Int.init) {
        dispatchGuard["trustedOverlayPid"] = overlayPid
        dispatchGuard["trustedOverlayWindowId"] = overlayWindowId
      }
      nativeAction["dispatchGuard"] = dispatchGuard
    }
    let actionFact = mcpPublishDispatchedAction(
      session,
      action: action,
      actionState: "press",
      method: "keyboard-pid-fallback"
    )
    var result = runNativeCommandInProcess(type, nativeAction)
    result["actionFact"] = actionFact
    return result
  case "wait":
    let waitMs = boundedMcpInt(action["ms"], fallback: 1_000, min: 0, max: 10_000)
    usleep(useconds_t(waitMs * 1_000))
    return ["ok": true, "method": "timer", "waitMs": waitMs]
  case "findText":
    return mcpFindText(query: try mcpRequiredString(action["text"], "text"), maxMatches: boundedMcpInt(action["maxMatches"], fallback: 20, min: 1, max: 20), session: session)
  case "clickText":
    let match = mcpFindText(
      query: try mcpRequiredString(action["text"], "text"),
      maxMatches: 2,
      session: session,
      requirePressable: true
    )
    guard match["matchStatus"] as? String == "unique",
      let point = mcpPoint(match["point"]) else {
      return match
    }
    mcpMoveSemanticCursorBeforeDispatch(
      session,
      point: point,
      actionType: type,
      actionState: "press",
      method: "accessibility-press"
    )
    guard let targetApp = session.targetApp else {
      return ["ok": false, "reason": "clickText requires a target app"]
    }
    var nativeAction: [String: Any] = [
      "targetApp": targetApp,
      "text": try mcpRequiredString(action["text"], "text"),
    ]
    if let targetWindowId = session.targetWindowId {
      nativeAction["targetWindowId"] = targetWindowId
    }
    let native = runNativeCommandInProcess("pressText", nativeAction)
    return mergeDictionaries(match, native)
  case "setText":
    guard let targetApp = session.targetApp else {
      return ["ok": false, "reason": "setText requires a target app", "dispatched": false]
    }
    let query = try mcpRequiredString(action["query"], "query")
    let match = mcpFindText(
      query: query,
      maxMatches: 2,
      session: session,
      requireWritable: true
    )
    guard match["matchStatus"] as? String == "unique",
      let candidate = (match["matches"] as? [[String: Any]])?.first,
      let point = mcpPoint(match["point"]) else {
      return mergeDictionaries(match, ["ok": false, "dispatched": false])
    }
    var nativeAction: [String: Any] = [
      "targetApp": targetApp,
      "query": query,
      "text": action["text"] as? String ?? "",
      "selector": accessibilityCandidateSelector(candidate, query: query),
    ]
    if let targetWindowId = session.targetWindowId {
      nativeAction["targetWindowId"] = targetWindowId
    }
    mcpMoveSemanticCursorBeforeDispatch(
      session,
      point: point,
      actionType: type,
      actionState: "text-target",
      method: "accessibility-set-value"
    )
    return mergeDictionaries(match, runNativeCommandInProcess("setText", nativeAction))
  case "selectText":
    guard let targetApp = session.targetApp else {
      return ["ok": false, "reason": "selectText requires a target app", "dispatched": false]
    }
    let query = try mcpRequiredString(action["query"], "query")
    let match = mcpFindText(
      query: query,
      maxMatches: 2,
      session: session,
      requireWritable: true
    )
    guard match["matchStatus"] as? String == "unique",
      let candidate = (match["matches"] as? [[String: Any]])?.first else {
      return mergeDictionaries(match, ["ok": false, "dispatched": false])
    }
    var nativeAction = action
    nativeAction["targetApp"] = targetApp
    nativeAction["query"] = query
    nativeAction["selector"] = accessibilityCandidateSelector(candidate, query: query)
    if let targetWindowId = session.targetWindowId {
      nativeAction["targetWindowId"] = targetWindowId
    }
    return mergeDictionaries(match, runNativeCommandInProcess("selectText", nativeAction))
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
    let match = mcpFindText(
      query: nativeAction["text"] as? String ?? "",
      maxMatches: 2,
      session: session,
      requirePressable: true
    )
    guard match["matchStatus"] as? String == "unique",
      let point = mcpPoint(match["point"]) else {
      return mergeDictionaries(match, ["ok": false, "dispatched": false])
    }
    mcpMoveSemanticCursorBeforeDispatch(
      session,
      point: point,
      actionType: type,
      actionState: "press",
      method: "accessibility-press"
    )
    return mergeDictionaries(match, runNativeCommandInProcess("pressText", nativeAction))
  case "confirmText":
    guard let targetApp = session.targetApp else {
      return ["ok": false, "reason": "confirmText requires a target app"]
    }
    var nativeAction: [String: Any] = [
      "targetApp": targetApp,
      "query": try mcpRequiredString(action["query"], "query"),
    ]
    if let targetWindowId = session.targetWindowId {
      nativeAction["targetWindowId"] = targetWindowId
    }
    let match = mcpFindText(
      query: nativeAction["query"] as? String ?? "",
      maxMatches: 2,
      session: session,
      requireWritable: true
    )
    guard match["matchStatus"] as? String == "unique",
      let point = mcpPoint(match["point"]) else {
      return mergeDictionaries(match, ["ok": false, "dispatched": false])
    }
    mcpMoveSemanticCursorBeforeDispatch(
      session,
      point: point,
      actionType: type,
      actionState: "confirm",
      method: "accessibility-confirm"
    )
    return mergeDictionaries(match, runNativeCommandInProcess("confirmText", nativeAction))
  default:
    throw McpServerError(code: -32602, message: "Unsupported Computer Use action: \(type)")
  }
}

func mcpMoveSemanticCursorBeforeDispatch(
  _ session: McpComputerUseSession,
  point: [String: Double],
  actionType: String,
  actionState: String,
  method: String
) {
  _ = mcpPublishOverlay(
    session,
    point: point,
    actionType: actionType,
    actionState: actionState,
    method: method
  )
}

func mcpPublishDispatchedAction(
  _ session: McpComputerUseSession,
  action: [String: Any],
  actionState: String,
  method: String
) -> [String: Any] {
  let point = mcpVisualPoint(action: action, evidence: [:]) ?? session.agentCursor
  let overlay = mcpPublishOverlay(
    session,
    point: point,
    actionType: action["type"] as? String,
    actionState: actionState,
    method: method,
    recordMovement: false
  )
  return [
    "action": action["type"] as Any,
    "point": point as Any,
    "state": actionState,
    "dispatchState": "pending",
    "method": method,
    "overlayPublication": overlay["publication"] as Any,
    "systemCursorMoved": false,
  ]
}

func runNativeCommandInProcess(_ command: String, _ payload: [String: Any]) -> [String: Any] {
  let box = NativeCommandResultBox()
  Thread.current.threadDictionary[nativeCommandResultBoxKey] = box
  defer {
    Thread.current.threadDictionary.removeObject(
      forKey: nativeCommandResultBoxKey
    )
  }

  do {
    switch command {
    case "screenshot":
      try captureScreenshot(payload)
    case "observe":
      observe(payload)
    case "click":
      coordinateClick(payload)
    case "doubleClick", "rightClick", "scroll", "drag":
      var action = payload
      action["type"] = command
      unsupportedPointerAction(action)
    case "type", "typeText", "key", "pressKey", "hotkey", "paste":
      var action = payload
      action["type"] = command
      verifiedKeyboardFallback(action)
    case "setText":
      try setText(payload)
    case "selectText":
      try selectText(payload)
    case "pressText":
      try pressText(payload)
    case "confirmText":
      try confirmText(payload)
    default:
      return [
        "ok": false,
        "error": "Unsupported in-process native command: \(command)",
        "dispatched": false,
      ]
    }
  } catch let failure as NativeCommandError {
    return failure.result
  } catch {
    return [
      "ok": false,
      "error": "Native command failed: \(error.localizedDescription)",
      "dispatched": false,
    ]
  }

  return box.result ?? [
    "ok": false,
    "error": "Native command completed without a result",
    "dispatched": false,
  ]
}

func mcpPermissionDiagnostics() -> [String: Any] {
  let paths = helperBundlePaths()
  let signing = currentCodeSigningIdentity()
  let stablePath = ProcessInfo.processInfo.environment["MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH"] ?? "/Applications/Root Worker Computer Use.app"
  let usesStable = URL(fileURLWithPath: stablePath).standardizedFileURL.path == paths.bundle.standardizedFileURL.path
  let bundleIdentifier = Bundle.main.bundleIdentifier ?? "com.openai.root-worker-prototype.computer-use.dev"
  let signingIdentifier = signing["identifier"] as? String
  let signingAvailable = signing["status"] as? String == "available"
  let identityMatchesBundle = signingAvailable && signingIdentifier == bundleIdentifier
  let designatedRequirement = signing["designatedRequirement"] as? String ?? ""
  let hasDesignatedRequirement = !designatedRequirement.isEmpty
  let authorizationContinuity = !signingAvailable || !identityMatchesBundle || !hasDesignatedRequirement
    ? "unknown"
    : designatedRequirement.contains("cdhash")
      ? "code-hash"
      : "signed-requirement"
  return [
    "contract": "helper-as-mcp-server",
    "helperMode": "swift-native-mcp-server",
    "mcpServer": [
      "entrypoint": paths.executable.path,
      "pid": Int(getpid()),
      "ppid": Int(getppid()),
      "platform": "darwin",
      "overlaySocketPath": ProcessInfo.processInfo.environment["MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH"] as Any,
      "codeSigning": signing,
    ],
    "permissionSubject": [
      "bundleIdentifier": bundleIdentifier,
      "signingAvailable": signingAvailable,
      "signingIdentifier": signingIdentifier as Any,
      "signingIdentityMatchesBundle": identityMatchesBundle,
      "hasDesignatedRequirement": hasDesignatedRequirement,
      "authorizationContinuity": authorizationContinuity,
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
      "stablePermissionSubject": usesStable &&
        signingAvailable &&
        identityMatchesBundle &&
        hasDesignatedRequirement,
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
    "screenRecording": observation?["screenRecordingGranted"] as? Bool == true
      ? "granted"
      : observation?["screenshot"] == nil ? "unknown" : "granted",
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
  let result = runNativeCommandInProcess("screenshot", request)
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

func mcpFindText(
  query: String,
  maxMatches: Int,
  session: McpComputerUseSession,
  requirePressable: Bool = false,
  requireWritable: Bool = false
) -> [String: Any] {
  if session.observation == nil {
    observeMcpSession(session, reason: "find-text")
  }
  let normalized = normalizedAccessibilityMatchText(query) ?? ""
  let perception = session.observation?["perception"] as? [String: Any]
  let blockingCodes = Set([
    "accessibility-elements-truncated",
    "accessibility-traversal-truncated",
    "accessibility-permission-required",
    "perception-disabled",
    "target-unavailable",
    "target-window-unavailable",
    "explicit-target-window-unavailable",
  ])
  if perception?["enabled"] as? Bool != true {
    return [
      "ok": false,
      "method": "accessibility-text-match",
      "query": query,
      "matchStatus": "incomplete",
      "matchCount": 0,
      "matches": [],
      "candidates": [],
      "point": NSNull(),
      "reason": "Text targeting requires enabled target perception.",
    ]
  }
  if let limitation = (perception?["limitations"] as? [[String: String]])?.first(where: {
    blockingCodes.contains($0["code"] ?? "")
  }) {
    return [
      "ok": false,
      "method": "accessibility-text-match",
      "query": query,
      "matchStatus": "incomplete",
      "matchCount": 0,
      "matches": [],
      "candidates": [],
      "point": NSNull(),
      "reason": limitation["message"] ?? "Accessibility candidate extraction was incomplete.",
    ]
  }
  let elements = perception?["accessibilityElements"] as? [[String: Any]] ?? []
  let allMatches = elements.filter { element in
    return !normalized.isEmpty &&
      !accessibilityCandidateMatchingTextKeys(
        element,
        normalizedQuery: normalized
      ).isEmpty &&
      (!requirePressable || element["pressable"] as? Bool == true) &&
      (!requireWritable || element["writable"] as? Bool == true)
  }
  let matches = allMatches.prefix(maxMatches).map { element -> [String: Any] in
    var copy = element
    if copy["point"] == nil {
      copy["point"] = copy["center"]
    }
    return copy
  }
  let status = allMatches.count == 1 ? "unique" : allMatches.isEmpty ? "none" : "multiple"
  let reason: Any
  if allMatches.isEmpty {
    if requireWritable {
      reason = "No writable accessibility element matched text: \(query)"
    } else if requirePressable {
      reason = "No pressable accessibility element matched text: \(query)"
    } else {
      reason = "No visible accessibility element matched text: \(query)"
    }
  } else if allMatches.count > 1 {
    reason = "Multiple accessibility elements matched text: \(query)"
  } else {
    reason = NSNull()
  }
  return [
    "ok": status == "unique" || (!requirePressable && !requireWritable),
    "method": "accessibility-text-match",
    "query": query,
    "matchStatus": status,
    "matchCount": allMatches.count,
    "matches": Array(matches),
    "candidates": Array(matches),
    "point": matches.first?["point"] ?? NSNull(),
    "reason": reason,
  ]
}

func normalizeMcpAction(_ action: [String: Any]) throws -> [String: Any] {
  try rejectLegacyMcpExecutionMode(action)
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
    guard let text = action["text"] as? String else {
      throw McpServerError(code: -32602, message: "setText text must be a string AXValue")
    }
    normalized["text"] = text
  case "selectText":
    normalized["query"] = try mcpRequiredString(action["query"] ?? action["target"], "query")
    guard let selectionType = action["selectionType"] as? String,
      ["text", "cursor_before", "cursor_after"].contains(selectionType) else {
      throw McpServerError(code: -32602, message: "selectText selectionType must be text, cursor_before, or cursor_after")
    }
    normalized["selectionType"] = selectionType
    normalized["text"] = try mcpRequiredString(action["text"], "text")
  case "confirmText":
    normalized["query"] = try mcpRequiredString(action["query"] ?? action["target"] ?? action["text"], "query")
  case "type", "typeText", "paste":
    normalized["text"] = action["text"] as? String ?? ""
  case "key", "pressKey", "hotkey":
    normalized["key"] = try mcpRequiredString(action["key"], "key")
  case "wait":
    normalized["ms"] = boundedMcpInt(action["ms"], fallback: 1_000, min: 0, max: 10_000)
  default:
    throw McpServerError(code: -32602, message: "Unsupported Computer Use action: \(type)")
  }
  return normalized
}

func rejectLegacyMcpExecutionMode(_ action: [String: Any]) throws {
  if action.keys.contains("executionMode") {
    throw McpServerError(code: -32602, message: "executionMode is no longer supported; actions are target-bound or return a typed capability result")
  }
}

func pointFromMcpAction(_ action: [String: Any]) throws {
  guard number(action["x"]) != nil, number(action["y"]) != nil else {
    throw McpServerError(code: -32602, message: "\(action["type"] ?? "point") action requires x and y")
  }
}

func mcpPolicyForAction(_ action: [String: Any], session: McpComputerUseSession) -> [String: Any] {
  if let policy = mcpPolicyBeforeAction(action, session: session) {
    return policy
  }
  let risk = mcpRiskLevel(action)
  return mcpPolicy(kind: risk == "low" ? "low-risk" : "side-effect", risk: risk, allowed: true, reason: risk == "low" ? nil : "Computer Use side-effect action.", session: session)
}

func mcpPolicyBeforeAction(
  _ action: [String: Any],
  session: McpComputerUseSession
) -> [String: Any]? {
  let type = action["type"] as? String ?? ""
  let risk = mcpRiskLevel(action)
  if mcpIsUnsupportedTargetBoundAction(action) {
    return mcpPolicy(
      kind: "target-bound-action-unsupported",
      risk: risk,
      allowed: false,
      reason: "This action has no safe target-bound implementation; no application was activated and no native input was dispatched.",
      session: session
    )
  }
  if session.planOnly && (risk == "medium" || risk == "high") {
    return mcpPolicy(kind: "plan-only", risk: risk, allowed: false, reason: "Computer Use plan-only mode blocked this real desktop side-effect before native input.", session: session)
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
  if isWindowBound {
    let targetApp = session.observation?["targetApp"] as? [String: Any]
    let window = targetApp?["window"] as? [String: Any]
    guard let explicitWindowId = session.targetWindowId,
      let observedWindowId = number(window?["windowId"] ?? window?["id"]).map(Int.init),
      window?["minimized"] as? Bool != true else {
      return mcpPolicy(
        kind: "target-window-unavailable",
        risk: risk,
        allowed: false,
        reason: "A non-minimized exact target window id is required before target-bound dispatch.",
        session: session
      )
    }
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
    "confirmationAuthority": risk == "high" ? "host-policy" : NSNull(),
    "hostGated": risk == "high",
    "helperVerifiedApproval": false,
    "confirmationLimitation": risk == "high"
      ? "The native helper classifies risk but does not independently verify the MCP host approval fact."
      : NSNull(),
    "operationBoundary": "computer-use-transaction",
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
  if (type == "key" || type == "pressKey" || type == "hotkey"),
    let key = (action["key"] as? String)?.lowercased(),
    let modifiers = action["modifiers"] as? [String],
    modifiers.map({ $0.lowercased() }).contains(where: { ["cmd", "command", "meta"].contains($0) }),
    ["delete", "q", "w"].contains(key) {
    return "high"
  }
  return ["click", "clickText", "pressText", "doubleClick", "rightClick", "scroll", "type", "typeText", "paste", "key", "pressKey", "hotkey", "drag", "setText", "selectText", "confirmText"].contains(type) ? "medium" : "low"
}

func appendMcpTrace(
  _ session: McpComputerUseSession,
  action: Any,
  policy: [String: Any],
  evidence: Any,
  status: String,
  error: String?,
  beforeObservation: [String: Any]? = nil,
  dispatchObservation: [String: Any]? = nil,
  preserveSessionError: Bool = false,
  preActionObservationError: [String: Any]? = nil,
  postObservationError: [String: Any]? = nil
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
      dispatchObservation: dispatch,
      preActionObservationError: preActionObservationError,
      postObservationError: postObservationError
    ),
  ]
  session.trace.append(item)
  if session.trace.count > 80 {
    session.trace.removeFirst(session.trace.count - 80)
  }
  session.policy = policy
  if !preserveSessionError {
    session.status = status == "blocked" ? "active" : status == "failed" ? "error" : "active"
    session.error = error == nil ? nil : [
      "phase": "action",
      "message": error!,
      "atMs": nowUnixTimestampMs(),
    ]
  }
  session.updatedAtMs = nowUnixTimestampMs()
}

func mcpAudit(
  session: McpComputerUseSession,
  status: String,
  evidence: Any,
  beforeObservation: [String: Any]? = nil,
  dispatchObservation: [String: Any]? = nil,
  preActionObservationError: [String: Any]? = nil,
  postObservationError: [String: Any]? = nil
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
      "preActionObservationError": preActionObservationError as Any,
      "postObservationError": postObservationError as Any,
    ],
  ]
}

func traceMcpAction(_ action: [String: Any]) -> [String: Any] {
  if action["type"] as? String == "setText" ||
    action["type"] as? String == "selectText" ||
    action["type"] as? String == "type" ||
    action["type"] as? String == "typeText" ||
    action["type"] as? String == "paste" {
    var copy = action
    let text = copy.removeValue(forKey: "text") as? String ?? ""
    copy["textOmitted"] = true
    copy["characterCount"] = text.count
    if action["type"] as? String == "selectText" {
      let prefix = copy.removeValue(forKey: "prefix") as? String
      let suffix = copy.removeValue(forKey: "suffix") as? String
      copy["prefixProvided"] = prefix != nil
      copy["suffixProvided"] = suffix != nil
      if let prefix = prefix {
        copy["prefixCharacterCount"] = prefix.count
      }
      if let suffix = suffix {
        copy["suffixCharacterCount"] = suffix.count
      }
    }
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
  var summary: [String: Any] = [
    "ok": structured["ok"] as? Bool == true,
    "tool": structured["tool"] ?? "computer.unknown",
    "status": structured["status"] ?? "unknown",
  ]
  mcpAssign(&summary, "policyKind", (structured["policy"] as? [String: Any])?["kind"])
  mcpAssign(&summary, "error", structured["error"])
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
  let observation = result["observation"] as? [String: Any] ??
    state?["observation"] as? [String: Any]
  var compact: [String: Any] = [
    "protocol": "computer-use-facts-v1",
    "ok": result["ok"] as? Bool == true,
    "tool": result["tool"] ?? "computer.unknown",
    "status": result["status"] ?? "unknown",
  ]
  mcpAssign(&compact, "scopeRef", result["scopeRef"])
  mcpAssign(&compact, "foreground", result["foreground"])
  mcpAssign(&compact, "foregroundDisabled", result["foregroundDisabled"])
  mcpAssign(&compact, "cleanup", result["cleanup"])
  mcpAssign(&compact, "recoveryRequired", result["recoveryRequired"])
  if let scalarState = result["state"] as? String {
    compact["state"] = scalarState
  }
  mcpAssign(&compact, "sequence", observation?["sequence"] ?? state?["sequence"])
  mcpAssign(&compact, "error", result["error"])
  let tool = result["tool"] as? String ?? ""
  let policy = result["policy"] as? [String: Any]
  let evidence = result["evidence"] as? [String: Any]
  if result["permissions"] is [String: Any] {
    compact["permissions"] = mcpCompactPermissions(result["permissions"])
  }
  if let policy = policy {
    compact["policy"] = mcpCompactPolicy(policy)
  }
  if let target = mcpCompactTarget(state: state, observation: observation) {
    compact["target"] = target
  }
  switch tool {
  case "computer.inventory":
    compact["inventory"] = mcpCompactInventory(result["inventory"])
    return mcpPrunedJsonObject(compact)
  case "computer.observe":
    compact["observation"] = mcpCompactObservation(state, observation: observation)
    mcpAssign(&compact, "matches", result["matches"])
    mcpAssign(&compact, "scopeRef", result["scopeRef"])
    mcpAssign(&compact, "recoveryOnly", result["recoveryOnly"])
    mcpAssign(&compact, "actAllowed", result["actAllowed"])
  case "computer.start", "computer.stop":
    mcpAssign(&compact, "overlay", result["overlay"])
    mcpAssign(&compact, "terminal", result["terminal"])
    mcpAssign(&compact, "openIntent", result["openIntent"])
    mcpAssign(&compact, "openCommitted", result["openCommitted"])
  case "computer.act":
    let action = result["action"] as? [String: Any]
    if let action {
      compact["action"] = ["type": action["type"] ?? "unknown"]
    }
    var compactResult = mcpCompactActionResult(result)
    if let activation = compactResult.removeValue(forKey: "activation") {
      compact["activation"] = activation
    }
    compact["result"] = compactResult
    compact["execution"] = mcpCompactExecution(result)
    if let restoration = result["foregroundRestoration"] as? [String: Any] {
      compact["foregroundRestoration"] = mcpPrunedJsonObject([
        "status": restoration["status"] as Any? ?? NSNull(),
        "restored": restoration["restored"] as Any? ?? NSNull(),
        "reason": restoration["reason"] as Any? ?? NSNull(),
        "sourcePid": restoration["sourcePid"] as Any? ?? NSNull(),
        "sourceIdentityKind":
          restoration["sourceIdentityKind"] as Any? ?? NSNull(),
        "restorationStrength":
          restoration["restorationStrength"] as Any? ?? NSNull(),
      ])
    }
    if let summary = result["summary"] {
      compact["summary"] = summary
    }
    if let steps = result["steps"] as? [[String: Any]] {
      compact["steps"] = Array(steps.prefix(maxMcpBatchActions)).map {
        [
          "index": $0["index"] ?? NSNull(),
          "status": $0["status"] ?? "unknown",
          "action": ($0["action"] as? [String: Any])?["type"] ?? "unknown",
        ]
      }
    }
  default:
    break
  }

  var limitations: [[String: Any]] = []
  if tool != "computer.act",
    let limitation = evidence?["limitation"] as? [String: Any] {
    limitations.append(limitation)
  }
  if let values = result["limitations"] as? [[String: Any]] {
    limitations.append(contentsOf: values)
  }
  if let values = observation?["limitations"] as? [[String: Any]], tool == "computer.observe" {
    limitations.append(contentsOf: values)
  }
  if !limitations.isEmpty {
    compact["limitations"] = Array(limitations.prefix(3)).map(mcpCompactLimitation)
  }
  return mcpEnforceCompactBudget(mcpPrunedJsonObject(compact))
}

func mcpCompactInventory(_ value: Any?) -> [String: Any] {
  guard let inventory = value as? [String: Any] else {
    return [:]
  }
  let windowLimit = 8
  var remaining = windowLimit
  var apps: [[String: Any]] = []
  for app in (inventory["apps"] as? [[String: Any]]) ?? [] where remaining > 0 {
    let windows = ((app["windows"] as? [[String: Any]]) ?? [])
      .prefix(remaining)
      .compactMap { window -> [String: Any]? in
        guard let targetRef = window["targetRef"] as? String else {
          return nil
        }
        return mcpPrunedJsonObject([
          "title": boundedText(window["title"] as? String, 120) as Any,
          "bounds": window["bounds"] as Any,
          "targetRef": targetRef,
          "windowId": window["windowId"] as Any,
        ])
      }
    guard !windows.isEmpty else {
      continue
    }
    remaining -= windows.count
    apps.append(mcpPrunedJsonObject([
      "name": boundedText(app["name"] as? String, 80) as Any,
      "bundleIdentifier": app["bundleIdentifier"] as Any,
      "processIdentifier": app["processIdentifier"] as Any,
      "processStartedAtMs": app["processStartedAtMs"] as Any,
      "windows": windows,
    ]))
  }
  return mcpPrunedJsonObject([
    "apps": apps,
    "appCount": inventory["appCount"] as Any,
    "windowCount": inventory["windowCount"] as Any,
    "returnedWindowCount": windowLimit - remaining,
    "truncated": number(inventory["windowCount"]).map(Int.init) ?? 0 > windowLimit,
    "accessibilityTrusted": inventory["accessibilityTrusted"] as Any? ?? NSNull(),
    "screenRecordingGranted": inventory["screenRecordingGranted"] as Any? ?? NSNull(),
    "targetCapabilityTtlMs": inventory["targetCapabilityTtlMs"] as Any,
  ])
}

func mcpAssign(_ target: inout [String: Any], _ key: String, _ value: Any?) {
  guard let value = value, !(value is NSNull) else {
    return
  }
  if let string = value as? String, string.isEmpty {
    return
  }
  if let array = value as? [Any], array.isEmpty {
    return
  }
  if let dictionary = value as? [String: Any], dictionary.isEmpty {
    return
  }
  target[key] = value
}

func mcpPrunedJsonObject(_ value: [String: Any]) -> [String: Any] {
  var result: [String: Any] = [:]
  for (key, item) in value {
    if item is NSNull {
      continue
    }
    if let nested = item as? [String: Any] {
      let pruned = mcpPrunedJsonObject(nested)
      if !pruned.isEmpty {
        result[key] = pruned
      }
      continue
    }
    if let array = item as? [[String: Any]] {
      let pruned = array.map(mcpPrunedJsonObject).filter { !$0.isEmpty }
      if !pruned.isEmpty {
        result[key] = pruned
      }
      continue
    }
    result[key] = item
  }
  return result
}

func mcpCompactTarget(
  state: [String: Any]?,
  observation: [String: Any]?
) -> [String: Any]? {
  let stateTarget = state?["target"] as? [String: Any]
  let targetApp = observation?["targetApp"] as? [String: Any] ??
    state?["targetApp"] as? [String: Any]
  let targetWindow = stateTarget?["window"] as? [String: Any] ??
    targetApp?["window"] as? [String: Any]
  var target: [String: Any] = [:]
  let application = canonicalAppFact(targetApp)
  if !(application is NSNull) {
    target["application"] = application
  } else if let identifier = stateTarget?["app"] as? String {
    target["application"] = ["identifier": identifier]
  }
  if let window = mcpCompactWindowFact(targetWindow) {
    target["window"] = window
  }
  mcpAssign(&target, "visibility", observation?["targetVisibility"] ?? state?["targetVisibility"])
  return target.isEmpty ? nil : mcpPrunedJsonObject(target)
}

func mcpCompactFindTextResult(
  _ evidence: [String: Any]?,
  status: String?
) -> [String: Any] {
  let matches = evidence?["matches"] as? [[String: Any]] ??
    evidence?["candidates"] as? [[String: Any]] ?? []
  var result: [String: Any] = [
    "ok": (evidence?["ok"] as? Bool) ?? (status == "completed"),
    "method": evidence?["method"] ?? "accessibility-text-match",
    "matchStatus": evidence?["matchStatus"] ?? "unknown",
    "matchCount": matches.count,
  ]
  if !matches.isEmpty {
    result["matches"] = Array(matches.prefix(8)).map(mcpCompactControlFact)
  }
  return mcpPrunedJsonObject(result)
}

func mcpCompactActivationStage(_ value: [String: Any]) -> [String: Any] {
  var compact: [String: Any] = [:]
  for key in [
    "backend",
    "status",
    "code",
    "exited",
    "permissionClassification",
    "targetPid",
    "requestStartMs",
    "requestEndMs",
  ] {
    mcpAssign(&compact, key, value[key])
  }
  return mcpPrunedJsonObject(compact)
}

func mcpCompactForegroundLeaseActivation(
  _ value: [String: Any]
) -> [String: Any] {
  var compact: [String: Any] = [:]
  if let request = value["request"] as? [String: Any] {
    var stages: [String: Any] = [:]
    for stage in ["jxa"] {
      if let stageValue = request[stage] as? [String: Any] {
        stages[stage] = mcpCompactActivationStage(stageValue)
      }
    }
    mcpAssign(&compact, "stages", stages)
  }
  for key in [
    "targetEverOwnedForeground",
    "unexpectedForegroundObserved",
    "retrySafe",
    "reconciliationRequired",
    "code",
  ] {
    mcpAssign(&compact, key, value[key])
  }
  if let foreground = value["foreground"] as? [String: Any] {
    var compactForeground: [String: Any] = [:]
    for key in [
      "resolution",
      "systemFocusedPid",
      "workspaceFrontmostPid",
      "disagreement",
    ] {
      mcpAssign(&compactForeground, key, foreground[key])
    }
    mcpAssign(&compact, "foreground", compactForeground)
  }
  if let timing = value["timing"] as? [String: Any] {
    var compactTiming: [String: Any] = [:]
    for key in [
      "requestTimeoutMs",
      "proofWindowMs",
      "totalCapMs",
      "firstTargetObservedMs",
      "completedMs",
    ] {
      mcpAssign(&compactTiming, key, timing[key])
    }
    mcpAssign(&compact, "timing", compactTiming)
  }
  return mcpPrunedJsonObject(compact)
}

func mcpCompactActionResult(_ result: [String: Any]) -> [String: Any] {
  let evidence = result["evidence"] as? [String: Any]
  var compact: [String: Any] = [
    "ok": evidence?["ok"] as? Bool ?? ((result["status"] as? String) == "completed"),
  ]
  mcpAssign(&compact, "method", evidence?["method"])
  mcpAssign(&compact, "dispatchMode", evidence?["dispatchMode"])
  mcpAssign(&compact, "dispatchState", evidence?["dispatchState"])
  mcpAssign(&compact, "matchStatus", evidence?["matchStatus"])
  mcpAssign(&compact, "characterCount", evidence?["characterCount"])
  mcpAssign(&compact, "valueType", evidence?["valueType"])
  mcpAssign(&compact, "selectionType", evidence?["selectionType"])
  mcpAssign(&compact, "range", evidence?["range"])
  mcpAssign(&compact, "waitMs", evidence?["waitMs"])
  mcpAssign(&compact, "dispatched", evidence?["dispatched"])
  mcpAssign(&compact, "retrySafe", evidence?["retrySafe"])
  mcpAssign(
    &compact,
    "reconciliationRequired",
    evidence?["reconciliationRequired"]
  )
  if let foregroundLease = evidence?["foregroundLease"] as? [String: Any],
    let activation = foregroundLease["activation"] as? [String: Any] {
    compact["activation"] = mcpCompactForegroundLeaseActivation(activation)
  }
  if let partialSideEffect = evidence?["partialSideEffect"] as? [String: Any] {
    compact["partialSideEffect"] = mcpPrunedJsonObject(partialSideEffect)
  }
  if let matched = evidence?["matchedElement"] as? [String: Any] {
    compact["control"] = mcpCompactControlFact(matched)
  }
  if let limitation = evidence?["limitation"] as? [String: Any] {
    compact["limitation"] = mcpCompactLimitation(limitation)
  }
  if let visualProof = evidence?["visualProof"] as? [String: Any] {
    compact["visualProof"] = mcpCompactVisualProof(visualProof)
  }
  if let executionEvidence = evidence?["executionEvidence"] as? [String: Any] {
    compact["executionEvidence"] = [
      "strength": executionEvidence["strength"] ?? "unknown",
      "consumptionAcknowledged":
        executionEvidence["consumptionAcknowledged"] as? Bool == true,
      "verifiedBy": Array(
        (executionEvidence["verifiedBy"] as? [String] ?? []).prefix(8)
      ),
    ]
  }
  var recipient: [String: Any] = [:]
  for (sourceKey, compactKey) in [
    ("recipientInitial", "initial"),
    ("recipientBefore", "before"),
    ("recipientAfter", "after"),
  ] {
    if let proof = evidence?[sourceKey] as? [String: Any] {
      var compactProof: [String: Any] = [
        "verified": proof["verified"] as? Bool == true,
      ]
      mcpAssign(&compactProof, "processIdentifier", proof["targetPid"])
      mcpAssign(
        &compactProof,
        "applicationIdentifier",
        proof["targetBundleIdentifier"]
      )
      mcpAssign(&compactProof, "windowId", proof["targetWindowId"])
      compactProof["verifiedBy"] = Array(
        (proof["verifiedBy"] as? [String] ?? []).prefix(8)
      )
      if let visibility = proof["visibility"] as? [String: Any] {
        var compactVisibility: [String: Any] = [
          "verified": visibility["verified"] as? Bool == true,
          "verifiedBy": Array(
            (visibility["verifiedBy"] as? [String] ?? []).prefix(8)
          ),
        ]
        mcpAssign(&compactVisibility, "source", visibility["source"])
        mcpAssign(
          &compactVisibility,
          "topmostCoveringPid",
          visibility["topmostCoveringPid"]
        )
        mcpAssign(
          &compactVisibility,
          "topmostCoveringWindowId",
          visibility["topmostCoveringWindowId"]
        )
        compactProof["visibility"] = mcpPrunedJsonObject(compactVisibility)
      }
      recipient[compactKey] = mcpPrunedJsonObject(compactProof)
    }
  }
  mcpAssign(&compact, "recipient", recipient)
  if let postActionVisual = result["postActionVisual"] as? [String: Any] {
    compact["postActionVisual"] = mcpCompactPostActionVisual(postActionVisual)
  }
  return mcpPrunedJsonObject(compact)
}

func mcpCompactPostActionVisual(_ visual: [String: Any]) -> [String: Any] {
  var compact: [String: Any] = [:]
  for key in ["capturePhase", "mode", "status", "executed", "dispatch", "observationSequence", "stability", "settled", "source", "target", "omission"] {
    mcpAssign(&compact, key, visual[key])
  }
  return mcpPrunedJsonObject(compact)
}

func mcpCompactVisualProof(_ proof: [String: Any]) -> [String: Any] {
  var compact: [String: Any] = [:]
  mcpAssign(&compact, "logicalMovement", proof["logicalMovement"])
  mcpAssign(&compact, "overlayPublication", proof["overlayPublication"])
  mcpAssign(&compact, "nativeDispatch", proof["nativeDispatch"])
  return mcpPrunedJsonObject(compact)
}

func mcpCompactExecution(_ result: [String: Any]) -> [String: Any] {
  let evidence = result["evidence"] as? [String: Any]
  let method = evidence?["method"] as? String ?? ""
  let usesNativeDispatch =
    evidence?["dispatchAttempted"] as? Bool == true ||
    method.hasPrefix("accessibility-")
  return [
    "executed": (result["status"] as? String) == "completed" &&
      (usesNativeDispatch
        ? evidence?["dispatched"] as? Bool == true
        : evidence?["ok"] as? Bool == true),
    "dispatch": evidence?["dispatchMode"] ??
      (usesNativeDispatch ? "unsupported" : "none"),
  ]
}

func mcpCompactOverlay(_ overlay: [String: Any]) -> [String: Any] {
  var compact: [String: Any] = [
    "visible": overlay["visible"] as? Bool == true,
  ]
  mcpAssign(&compact, "state", overlay["state"])
  if overlay["visible"] as? Bool != true {
    mcpAssign(&compact, "reason", overlay["reason"])
  }
  return mcpPrunedJsonObject(compact)
}

func mcpCompactHelperIdentity(_ diagnostics: [String: Any]?) -> [String: Any]? {
  guard let subject = diagnostics?["permissionSubject"] as? [String: Any] else {
    return nil
  }
  var helper: [String: Any] = [:]
  mcpAssign(
    &helper,
    "identifier",
    subject["bundleIdentifier"] ?? subject["signingIdentifier"]
  )
  mcpAssign(&helper, "stable", subject["stablePermissionSubject"])
  return helper.isEmpty ? nil : mcpPrunedJsonObject(helper)
}

func mcpCompactLimitation(_ limitation: [String: Any]) -> [String: Any] {
  [
    "code": limitation["code"] ?? "computer-use-limitation",
    "message": limitation["message"] ?? "Computer Use evidence is incomplete.",
  ]
}

let mcpCompactBudgetBytes = 1_200

func mcpEnforceCompactBudget(_ value: [String: Any]) -> [String: Any] {
  if value["binding"] != nil {
    return mcpEnforceAppInterfaceCompactBudget(value)
  }
  var firstPass = mcpBoundCompactValue(
    value,
    stringLimit: 160,
    arrayLimit: 8
  ) as? [String: Any] ?? value
  firstPass = mcpRestoreOpaqueCapabilities(original: value, bounded: firstPass)
  if mcpJsonByteCount(firstPass) <= mcpCompactBudgetBytes {
    return firstPass
  }
  var secondPass = mcpBoundCompactValue(
    firstPass,
    stringLimit: 100,
    arrayLimit: 1
  ) as? [String: Any] ?? firstPass
  secondPass = mcpRestoreOpaqueCapabilities(
    original: firstPass,
    bounded: secondPass
  )
  for key in [
    "observation",
    "overlay",
    "helper",
    "limitations",
  ] where mcpJsonByteCount(secondPass) > mcpCompactBudgetBytes {
    secondPass.removeValue(forKey: key)
  }
  if mcpJsonByteCount(secondPass) > mcpCompactBudgetBytes,
    secondPass["tool"] as? String == "computer.observe",
    let matches = secondPass["matches"] as? [[String: Any]] {
    let capabilityOnlyMatches = matches.compactMap { match -> [String: Any]? in
      guard let componentRef = match["componentRef"] as? String else {
        return nil
      }
      return ["componentRef": componentRef]
    }
    if !capabilityOnlyMatches.isEmpty {
      secondPass["matches"] = capabilityOnlyMatches
    }
  }
  if mcpJsonByteCount(secondPass) <= mcpCompactBudgetBytes {
    return mcpPrunedJsonObject(secondPass)
  }
  var fallback: [String: Any] = [
    "protocol": secondPass["protocol"] ?? "computer-use-facts-v1",
    "ok": secondPass["ok"] as? Bool == true,
    "tool": secondPass["tool"] ?? "computer.unknown",
    "status": secondPass["status"] ?? "unknown",
  ]
  for key in [
    "recoveryOnly",
    "actAllowed",
    "foregroundDisabled",
    "cleanup",
    "recoveryRequired",
    "matches",
    "matchesTruncated",
    "binding",
    "sequence",
    "action",
    "permissions",
    "target",
    "policy",
    "result",
    "execution",
    "foregroundRestoration",
    "activation",
    "error",
  ] {
    mcpAssign(&fallback, key, secondPass[key])
  }
  mcpAssign(&fallback, "foregroundDisabled", value["foregroundDisabled"])
  mcpAssign(&fallback, "recoveryRequired", value["recoveryRequired"])
  if let cleanup = mcpEssentialCleanupFact(value["cleanup"]) {
    fallback["cleanup"] = cleanup
  }
  if let matches = value["matches"] as? [[String: Any]] {
    let componentMatches = matches.compactMap { match -> [String: Any]? in
      guard let componentRef = match["componentRef"] as? String else {
        return nil
      }
      return ["componentRef": componentRef]
    }
    fallback["matches"] = Array(componentMatches.prefix(1))
    if componentMatches.count > 1 {
      fallback["matchesTruncated"] = true
    }
  }
  var boundedFallback = mcpBoundCompactValue(
    mcpPrunedJsonObject(fallback),
    stringLimit: 80,
    arrayLimit: 1
  ) as? [String: Any] ?? fallback
  boundedFallback = mcpRestoreOpaqueCapabilities(
    original: fallback,
    bounded: boundedFallback
  )
  if var result = boundedFallback["result"] as? [String: Any],
    mcpJsonByteCount(boundedFallback) > mcpCompactBudgetBytes {
    result.removeValue(forKey: "matches")
    result.removeValue(forKey: "control")
    boundedFallback["result"] = result
  }
  if mcpJsonByteCount(boundedFallback) <= mcpCompactBudgetBytes {
    return mcpPrunedJsonObject(boundedFallback)
  }
  return mcpFitEssentialFactsToBudget(
    boundedFallback,
    budgetBytes: mcpCompactBudgetBytes
  )
}

func mcpRestoreOpaqueCapabilities(
  original: [String: Any],
  bounded: [String: Any]
) -> [String: Any] {
  let capabilityKeys = Set(["componentRef", "targetRef", "scopeRef"])
  var restored = bounded
  for (key, boundedValue) in bounded {
    guard let originalValue = original[key] else {
      continue
    }
    if capabilityKeys.contains(key),
      let capability = originalValue as? String {
      restored[key] = capability
      continue
    }
    if let originalObject = originalValue as? [String: Any],
      let boundedObject = boundedValue as? [String: Any] {
      restored[key] = mcpRestoreOpaqueCapabilities(
        original: originalObject,
        bounded: boundedObject
      )
      continue
    }
    if let originalArray = originalValue as? [[String: Any]],
      let boundedArray = boundedValue as? [[String: Any]] {
      restored[key] = boundedArray.enumerated().map { index, item in
        guard index < originalArray.count else {
          return item
        }
        return mcpRestoreOpaqueCapabilities(
          original: originalArray[index],
          bounded: item
        )
      }
    }
  }
  return restored
}

func mcpEnforceAppInterfaceCompactBudget(_ value: [String: Any]) -> [String: Any] {
  let binding = value["binding"] as? [String: Any]
  for elementLimit in [8, 1, 0] {
    var candidate = mcpBoundCompactValue(
      value,
      stringLimit: elementLimit > 1 ? 160 : 80,
      arrayLimit: max(1, elementLimit)
    ) as? [String: Any] ?? value
    candidate["binding"] = binding
    if elementLimit <= 1 {
      for key in ["observation", "overlay", "helper", "limitations"] {
        candidate.removeValue(forKey: key)
      }
    }
    candidate = mcpPrunedJsonObject(candidate)
    if mcpJsonByteCount(candidate) <= mcpCompactBudgetBytes {
      return candidate
    }
  }
  let essential = mcpEssentialCompactFacts(value)
  for causeStringBudget in [80, 48, 32, 24, 16, 12, 8, 4] {
    let result = essential["result"] as? [String: Any]
    let safetyEvidence = result.flatMap(mcpMinimalSafetyEvidence)
    let hasActivationSafety =
      value["activation"] != nil ||
      (safetyEvidence?["activation"] as? [String: Any]) != nil
    let executed = (essential["execution"] as? [String: Any])?["executed"]
      as? Bool
    let includeSafetyEvidenceOptions =
      executed == false && safetyEvidence != nil && !hasActivationSafety
        ? [true, false]
        : [true]
    for includeSafetyEvidence in includeSafetyEvidenceOptions {
      var safetyCandidate: [String: Any] = [
        "protocol": "computer-use-facts-v1",
        "ok": value["ok"] as? Bool == true,
        "tool": value["tool"] ?? "computer.unknown",
        "status": value["status"] ?? "unknown",
      ]
      mcpAssign(&safetyCandidate, "binding", binding)
      mcpAssign(&safetyCandidate, "action", essential["action"])
      mcpAssign(&safetyCandidate, "activation", essential["activation"])
      if let policy = essential["policy"] {
        safetyCandidate["policy"] = mcpBoundCompactUtf8Strings(
          policy,
          maxBytes: causeStringBudget
        )
      }
      if let limitation = result?["limitation"] {
        safetyCandidate["result"] = [
          "limitation": mcpBoundCompactUtf8Strings(
            limitation,
            maxBytes: causeStringBudget
          ),
        ]
      }
      if includeSafetyEvidence, let safetyEvidence = safetyEvidence {
        safetyCandidate["safetyEvidence"] = safetyEvidence
      }
      if let execution = essential["execution"] as? [String: Any] {
        safetyCandidate["execution"] = [
          "executed": execution["executed"] as? Bool == true,
        ]
      }
      safetyCandidate = mcpPrunedJsonObject(safetyCandidate)
      if mcpJsonByteCount(safetyCandidate) <= mcpCompactBudgetBytes {
        return safetyCandidate
      }
    }
  }
  return [
    "protocol": "computer-use-facts-v1",
    "ok": false,
    "tool": value["tool"] ?? "computer.unknown",
    "status": "failed",
    "error": [
      "code": "app-interface-identity-exceeds-compact-budget",
      "message": "The exact app binding identity could not fit in the Computer Use result budget.",
    ],
  ]
}

func mcpEssentialCompactFacts(_ value: [String: Any]) -> [String: Any] {
  let target = value["target"] as? [String: Any]
  let application = target?["application"] as? [String: Any]
  let window = target?["window"] as? [String: Any]
  let policy = value["policy"] as? [String: Any]
  let result = value["result"] as? [String: Any]
  let limitation = result?["limitation"] as? [String: Any]
  let execution = value["execution"] as? [String: Any]
  var essential: [String: Any] = [
    "protocol": value["protocol"] ?? "computer-use-facts-v1",
    "ok": value["ok"] as? Bool == true,
    "tool": value["tool"] ?? "computer.unknown",
    "status": value["status"] ?? "unknown",
  ]
  for key in [
    "sequence", "error", "recoveryOnly", "actAllowed",
    "foregroundDisabled", "recoveryRequired",
  ] {
    mcpAssign(&essential, key, value[key])
  }
  if let cleanup = mcpEssentialCleanupFact(value["cleanup"]) {
    essential["cleanup"] = cleanup
  }
  if let matches = value["matches"] as? [[String: Any]] {
    let componentMatches = matches.compactMap { match -> [String: Any]? in
      guard let componentRef = match["componentRef"] as? String else {
        return nil
      }
      return ["componentRef": componentRef]
    }
    essential["matches"] = Array(componentMatches.prefix(1))
    if componentMatches.count > 1 {
      essential["matchesTruncated"] = true
    }
  }
  mcpAssign(&essential, "activation", value["activation"])
  if let binding = value["binding"] as? [String: Any] {
    let application = binding["application"] as? [String: Any]
    let window = binding["window"] as? [String: Any]
    essential["binding"] = mcpPrunedJsonObject([
      "application": mcpPrunedJsonObject([
        "processIdentifier": application?["processIdentifier"] as Any,
        "identifier": application?["identifier"] as Any,
      ]),
      "window": mcpPrunedJsonObject([
        "id": window?["id"] as Any,
      ]),
    ])
  }
  if let action = value["action"] as? [String: Any],
    let type = action["type"] {
    essential["action"] = ["type": type]
  }
  if let permissions = value["permissions"] as? [String: Any] {
    essential["permissions"] = [
      "accessibilityTrusted": permissions["accessibilityTrusted"] ?? "unknown",
      "screenRecording": permissions["screenRecording"] ?? "unknown",
    ]
  }
  if target != nil {
    var targetFact: [String: Any] = [:]
    if let application = application {
      if let identifier = application["identifier"] {
        targetFact["application"] = ["identifier": identifier]
      } else if let name = application["name"] {
        targetFact["application"] = ["name": name]
      }
    }
    if let window = window {
      var windowFact: [String: Any] = [:]
      mcpAssign(&windowFact, "id", window["id"])
      mcpAssign(&windowFact, "category", window["category"])
      mcpAssign(&targetFact, "window", windowFact)
    }
    mcpAssign(&targetFact, "visibility", target?["visibility"])
    mcpAssign(&essential, "target", targetFact)
  }
  if let policy = policy {
    var policyFact: [String: Any] = [:]
    for key in [
      "kind",
      "allowed",
      "reason",
      "riskLevel",
      "requiresConfirmation",
      "confirmationSatisfied",
    ] {
      mcpAssign(&policyFact, key, policy[key])
    }
    mcpAssign(&essential, "policy", policyFact)
  }
  if let result = result {
    var resultFact: [String: Any] = [:]
    for key in ["ok", "dispatched"] {
      mcpAssign(&resultFact, key, result[key])
    }
    if let limitation = limitation {
      resultFact["limitation"] = [
        "code": limitation["code"] ?? "computer-use-limitation",
        "message": limitation["message"] ??
          "Computer Use evidence is incomplete.",
      ]
    }
    if let postActionVisual = result["postActionVisual"] as? [String: Any] {
      resultFact["postActionVisual"] = mcpCompactPostActionVisual(
        postActionVisual
      )
    }
    if let executionEvidence = result["executionEvidence"] as? [String: Any] {
      resultFact["executionEvidence"] = [
        "strength": executionEvidence["strength"] ?? "unknown",
        "consumptionAcknowledged":
          executionEvidence["consumptionAcknowledged"] as? Bool == true,
        "verifiedBy": Array(
          (executionEvidence["verifiedBy"] as? [String] ?? []).prefix(4)
        ),
      ]
    }
    if let activation = result["activation"] as? [String: Any] {
      resultFact["activation"] = activation
    }
    if let recipient = result["recipient"] as? [String: Any] {
      var recipientFact: [String: Any] = [:]
      for stage in ["initial", "before", "after"] {
        guard let proof = recipient[stage] as? [String: Any] else {
          continue
        }
        var proofFact: [String: Any] = [
          "verified": proof["verified"] as? Bool == true,
          "verifiedBy": Array(
            (proof["verifiedBy"] as? [String] ?? []).prefix(4)
          ),
        ]
        for key in ["processIdentifier", "applicationIdentifier", "windowId"] {
          mcpAssign(&proofFact, key, proof[key])
        }
        if let visibility = proof["visibility"] as? [String: Any] {
          var visibilityFact: [String: Any] = [
            "verified": visibility["verified"] as? Bool == true,
            "verifiedBy": Array(
              (visibility["verifiedBy"] as? [String] ?? []).prefix(4)
            ),
          ]
          for key in ["source", "topmostCoveringPid", "topmostCoveringWindowId"] {
            mcpAssign(&visibilityFact, key, visibility[key])
          }
          proofFact["visibility"] = mcpPrunedJsonObject(visibilityFact)
        }
        recipientFact[stage] = mcpPrunedJsonObject(proofFact)
      }
      mcpAssign(&resultFact, "recipient", recipientFact)
    }
    mcpAssign(&essential, "result", resultFact)
  }
  if let restoration = value["foregroundRestoration"] as? [String: Any] {
    essential["foregroundRestoration"] = restoration
  }
  if let execution = execution {
    var executionFact: [String: Any] = [:]
    for key in ["executed", "dispatch"] {
      mcpAssign(&executionFact, key, execution[key])
    }
    mcpAssign(&essential, "execution", executionFact)
  }
  return mcpPrunedJsonObject(essential)
}

func mcpEssentialCleanupFact(_ value: Any?) -> [String: Any]? {
  guard let cleanup = value as? [String: Any] else {
    return nil
  }
  var fact: [String: Any] = [:]
  for key in [
    "status",
    "state",
    "originalScopeRef",
    "sourceStatus",
    "pollingStatus",
    "restorationPhase",
    "reason",
    "quitTakeover",
  ] {
    mcpAssign(&fact, key, cleanup[key])
  }
  if let restoration = cleanup["restoration"] as? [String: Any] {
    var restorationFact: [String: Any] = [:]
    for key in ["status", "restored", "reason"] {
      mcpAssign(&restorationFact, key, restoration[key])
    }
    mcpAssign(&fact, "restoration", restorationFact)
  }
  return mcpPrunedJsonObject(fact)
}

func mcpRestoreOpaqueEssentialFacts(
  _ candidate: inout [String: Any],
  essential: [String: Any]
) {
  for key in ["cleanup", "matches", "matchesTruncated"] {
    if let value = essential[key] {
      candidate[key] = value
    }
  }
}

func mcpFitEssentialFactsToBudget(
  _ value: [String: Any],
  budgetBytes: Int
) -> [String: Any] {
  let essential = mcpEssentialCompactFacts(value)
  for byteLimit in [48, 32, 24, 16, 12, 8, 4] {
    var candidate = mcpBoundCompactUtf8Strings(
      essential,
      maxBytes: byteLimit
    ) as? [String: Any] ?? essential
    mcpRestoreOpaqueEssentialFacts(&candidate, essential: essential)
    if mcpJsonByteCount(candidate) <= budgetBytes {
      return candidate
    }
  }
  var minimal = essential
  for key in ["sequence"] {
    minimal.removeValue(forKey: key)
  }
  if var target = minimal["target"] as? [String: Any] {
    target.removeValue(forKey: "visibility")
    if var window = target["window"] as? [String: Any] {
      window.removeValue(forKey: "category")
      target["window"] = window
    }
    minimal["target"] = target
  }
  if var policy = minimal["policy"] as? [String: Any] {
    policy.removeValue(forKey: "allowed")
    minimal["policy"] = policy
  }
  if var result = minimal["result"] as? [String: Any] {
    result.removeValue(forKey: "ok")
    result.removeValue(forKey: "dispatched")
    minimal["result"] = result
  }
  if var execution = minimal["execution"] as? [String: Any] {
    execution.removeValue(forKey: "dispatch")
    minimal["execution"] = execution
  }
  var boundedMinimal = mcpBoundCompactUtf8Strings(
    mcpPrunedJsonObject(minimal),
    maxBytes: 4
  ) as? [String: Any] ?? minimal
  mcpRestoreOpaqueEssentialFacts(&boundedMinimal, essential: essential)
  if mcpJsonByteCount(boundedMinimal) <= budgetBytes {
    return boundedMinimal
  }
  var safetyMinimal: [String: Any] = [
    "protocol": "computer-use-facts-v1",
    "ok": value["ok"] as? Bool == true,
    "tool": value["tool"] ?? "computer.unknown",
    "status": value["status"] ?? "unknown",
  ]
  mcpAssign(&safetyMinimal, "recoveryOnly", essential["recoveryOnly"])
  mcpAssign(&safetyMinimal, "actAllowed", essential["actAllowed"])
  mcpAssign(&safetyMinimal, "foregroundDisabled", essential["foregroundDisabled"])
  mcpAssign(&safetyMinimal, "cleanup", essential["cleanup"])
  mcpAssign(&safetyMinimal, "recoveryRequired", essential["recoveryRequired"])
  mcpAssign(&safetyMinimal, "matches", essential["matches"])
  mcpAssign(&safetyMinimal, "matchesTruncated", essential["matchesTruncated"])
  mcpAssign(&safetyMinimal, "action", essential["action"])
  mcpAssign(&safetyMinimal, "binding", essential["binding"])
  mcpAssign(&safetyMinimal, "policy", essential["policy"])
  mcpAssign(
    &safetyMinimal,
    "foregroundRestoration",
    essential["foregroundRestoration"]
  )
  mcpAssign(&safetyMinimal, "activation", essential["activation"])
  if let result = essential["result"] as? [String: Any],
    let limitation = result["limitation"] {
    safetyMinimal["result"] = ["limitation": limitation]
  }
  if let result = essential["result"] as? [String: Any],
    let safetyEvidence = mcpMinimalSafetyEvidence(result) {
    safetyMinimal["safetyEvidence"] = safetyEvidence
  }
  if let execution = essential["execution"] as? [String: Any] {
    safetyMinimal["execution"] = [
      "executed": execution["executed"] as? Bool == true,
    ]
  }
  var boundedSafetyMinimal = mcpBoundCompactUtf8Strings(
    mcpPrunedJsonObject(safetyMinimal),
    maxBytes: 12
  ) as? [String: Any] ?? safetyMinimal
  mcpRestoreOpaqueEssentialFacts(
    &boundedSafetyMinimal,
    essential: essential
  )
  if mcpJsonByteCount(boundedSafetyMinimal) <= budgetBytes {
    return boundedSafetyMinimal
  }
  var failure: [String: Any] = [
    "protocol": "computer-use-facts-v1",
    "ok": false,
    "tool": value["tool"] ?? "computer.unknown",
    "status": "failed",
    "actAllowed": false,
    "error": [
      "code": "component-capability-exceeds-compact-budget",
      "message":
        "The Computer Use component capability and cleanup facts could not fit in the result budget.",
    ],
  ]
  mcpAssign(&failure, "foregroundDisabled", essential["foregroundDisabled"])
  mcpAssign(&failure, "cleanup", essential["cleanup"])
  mcpAssign(&failure, "recoveryRequired", essential["recoveryRequired"])
  if mcpJsonByteCount(failure) <= budgetBytes {
    return failure
  }
  return [
    "protocol": "computer-use-facts-v1",
    "ok": false,
    "tool": value["tool"] ?? "computer.unknown",
    "status": "failed",
    "actAllowed": false,
    "error": [
      "code": "cleanup-facts-exceed-compact-budget",
      "message": "Computer Use cleanup facts could not fit in the result budget.",
    ],
  ]
}

func mcpCompactVerificationMask(_ values: Any?) -> Int {
  let bits = [
    "workspace-frontmost-application": 1,
    "system-focused-application": 2,
    "system-focused-exact-window": 4,
    "window-server-onscreen-order": 8,
    "topmost-point-coverage": 16,
    "post-dispatch-recipient-stability": 32,
  ]
  return (values as? [String] ?? []).reduce(0) {
    $0 | (bits[$1] ?? 0)
  }
}

func mcpMinimalSafetyEvidence(_ result: [String: Any]) -> [String: Any]? {
  var recipientSummary: [String: Any] = [:]
  if let recipient = result["recipient"] as? [String: Any] {
    for stage in ["initial", "before", "after"] {
      guard let proof = recipient[stage] as? [String: Any] else {
        continue
      }
      var proofSummary: [String: Any] = [
        "verified": proof["verified"] as? Bool == true,
        "proofMask": mcpCompactVerificationMask(proof["verifiedBy"]),
      ]
      mcpAssign(&proofSummary, "pid", proof["processIdentifier"])
      mcpAssign(&proofSummary, "windowId", proof["windowId"])
      if let visibility = proof["visibility"] as? [String: Any] {
        var visibilitySummary: [String: Any] = [
          "verified": visibility["verified"] as? Bool == true,
          "proofMask": mcpCompactVerificationMask(visibility["verifiedBy"]),
        ]
        if visibility["source"] as? String == "window-server-z-order" {
          visibilitySummary["source"] = "ws-z"
        }
        mcpAssign(
          &visibilitySummary,
          "pid",
          visibility["topmostCoveringPid"]
        )
        mcpAssign(
          &visibilitySummary,
          "windowId",
          visibility["topmostCoveringWindowId"]
        )
        proofSummary["visibility"] = mcpPrunedJsonObject(visibilitySummary)
      }
      recipientSummary[stage] = mcpPrunedJsonObject(proofSummary)
    }
  }
  var summary: [String: Any] = [:]
  mcpAssign(&summary, "recipient", recipientSummary)
  if let activation = result["activation"] as? [String: Any] {
    summary["activation"] = activation
  }
  if let execution = result["executionEvidence"] as? [String: Any] {
    summary["execution"] = [
      "stable": execution["strength"] as? String == "recipient-stable",
      "consumptionAcknowledged":
        execution["consumptionAcknowledged"] as? Bool == true,
      "proofMask": mcpCompactVerificationMask(execution["verifiedBy"]),
    ]
  }
  return summary.isEmpty ? nil : mcpPrunedJsonObject(summary)
}

func mcpBoundCompactUtf8Strings(_ value: Any, maxBytes: Int) -> Any {
  if let string = value as? String {
    return mcpTruncateUtf8(string, maxBytes: maxBytes)
  }
  if let dictionary = value as? [String: Any] {
    return dictionary.mapValues {
      mcpBoundCompactUtf8Strings($0, maxBytes: maxBytes)
    }
  }
  if let array = value as? [Any] {
    return array.map {
      mcpBoundCompactUtf8Strings($0, maxBytes: maxBytes)
    }
  }
  return value
}

func mcpTruncateUtf8(_ value: String, maxBytes: Int) -> String {
  if value.lengthOfBytes(using: .utf8) <= maxBytes {
    return value
  }
  let suffix = "…"
  let suffixBytes = suffix.lengthOfBytes(using: .utf8)
  if maxBytes <= suffixBytes {
    return ""
  }
  let contentBudget = maxBytes - suffixBytes
  var result = ""
  var usedBytes = 0
  for character in value {
    let text = String(character)
    let characterBytes = text.lengthOfBytes(using: .utf8)
    if usedBytes + characterBytes > contentBudget {
      break
    }
    result.append(character)
    usedBytes += characterBytes
  }
  return result + suffix
}

func mcpBoundCompactValue(
  _ value: Any,
  stringLimit: Int,
  arrayLimit: Int
) -> Any {
  if let string = value as? String {
    guard string.count > stringLimit else {
      return string
    }
    return String(string.prefix(max(0, stringLimit - 1))) + "…"
  }
  if let dictionary = value as? [String: Any] {
    return dictionary.mapValues {
      mcpBoundCompactValue(
        $0,
        stringLimit: stringLimit,
        arrayLimit: arrayLimit
      )
    }
  }
  if let array = value as? [Any] {
    return Array(array.prefix(arrayLimit)).map {
      mcpBoundCompactValue(
        $0,
        stringLimit: stringLimit,
        arrayLimit: arrayLimit
      )
    }
  }
  if let array = value as? [[String: Any]] {
    return Array(array.prefix(arrayLimit)).map {
      mcpBoundCompactValue(
        $0,
        stringLimit: stringLimit,
        arrayLimit: arrayLimit
      )
    }
  }
  return value
}

func mcpJsonByteCount(_ value: [String: Any]) -> Int {
  (try? JSONSerialization.data(withJSONObject: value, options: []).count) ?? Int.max
}

func mcpCompactPermissions(_ value: Any?) -> [String: Any] {
  let permissions = value as? [String: Any]
  return [
    "accessibilityTrusted": permissions?["accessibilityTrusted"] ?? "unknown",
    "screenRecording": permissions?["screenRecording"] ?? "unknown",
  ]
}

func mcpCompactPolicy(_ policy: [String: Any]) -> [String: Any] {
  var compact: [String: Any] = [
    "kind": policy["kind"] ?? "unknown",
    "allowed": policy["allowed"] as? Bool == true,
  ]
  mcpAssign(&compact, "reason", policy["reason"])
  if policy["requiresConfirmation"] as? Bool == true {
    mcpAssign(&compact, "riskLevel", policy["riskLevel"])
    compact["requiresConfirmation"] = true
  }
  if policy["confirmationSatisfied"] as? Bool == true {
    compact["confirmationSatisfied"] = true
  }
  mcpAssign(
    &compact,
    "confirmationAuthority",
    policy["confirmationAuthority"]
  )
  if policy["hostGated"] as? Bool == true {
    compact["hostGated"] = true
    compact["helperVerifiedApproval"] =
      policy["helperVerifiedApproval"] as? Bool == true
    mcpAssign(
      &compact,
      "confirmationLimitation",
      policy["confirmationLimitation"]
    )
  }
  return mcpPrunedJsonObject(compact)
}

func mcpCompactObservation(
  _ state: [String: Any]?,
  observation: [String: Any]?
) -> [String: Any] {
  let targetApp = observation?["targetApp"] as? [String: Any] ??
    state?["targetApp"] as? [String: Any]
  let frontmostApp = observation?["frontmostApp"] as? [String: Any] ??
    state?["frontmostApp"] as? [String: Any]
  let perception = observation?["perception"] as? [String: Any]
  let controls = perception?["accessibilityElements"] as? [[String: Any]] ?? []
  var compact: [String: Any] = [:]
  if let recipient = mcpCompactRecipientProof(
    observation?["recipientProof"]
  ) as? [String: Any] {
    compact["recipient"] = recipient
  }
  let targetApplication = canonicalAppFact(targetApp) as? [String: Any]
  let foregroundApplication = canonicalAppFact(frontmostApp) as? [String: Any]
  if !mcpSameApplication(foregroundApplication, targetApplication),
    let foregroundApplication = foregroundApplication {
    compact["foregroundApplication"] = foregroundApplication
  }
  if !controls.isEmpty {
    compact["controls"] = Array(controls.prefix(8)).map(mcpCompactControlFact)
    compact["controlCount"] = controls.count
    if controls.count > 8 {
      compact["controlsTruncated"] = true
    }
  }
  if let screenshot = observation?["screenshot"] as? [String: Any] {
    compact["screenshot"] = mcpCompactScreenshot(screenshot)
  }
  return mcpPrunedJsonObject(compact)
}

func mcpCompactRecipientProof(_ value: Any?) -> Any {
  guard let proof = value as? [String: Any] else {
    return NSNull()
  }
  return [
    "verified": proof["verified"] as? Bool == true,
    "source": proof["source"] ?? "unavailable",
  ]
}

func mcpSameApplication(
  _ left: [String: Any]?,
  _ right: [String: Any]?
) -> Bool {
  guard let left = left, let right = right else {
    return left == nil && right == nil
  }
  if let leftIdentifier = left["identifier"] as? String,
    let rightIdentifier = right["identifier"] as? String {
    return leftIdentifier == rightIdentifier
  }
  return left["name"] as? String == right["name"] as? String
}

func mcpCompactWindowFact(
  _ summary: [String: Any]?
) -> [String: Any]? {
  guard let summary = summary else {
    return nil
  }
  var result: [String: Any] = [
    "category": mcpCompactWindowCategory(summary),
  ]
  if let windowId = number(summary["id"] ?? summary["windowId"]).map(Int.init) {
    result["id"] = windowId
  }
  return result
}

func mcpCompactWindowCategory(_ summary: [String: Any]) -> String {
  if let category = summary["category"] as? String,
    ["standard", "dialog", "transient", "unknown"].contains(category) {
    return category
  }
  let size = summary["size"] as? [String: Any]
  let bounds = summary["bounds"] as? [String: Any]
  let width = number(size?["width"] ?? bounds?["width"]) ?? 0
  let height = number(size?["height"] ?? bounds?["height"]) ?? 0
  if width > 0 && height > 0 &&
    (width < 120 || height < 80 || width * height < 20_000) {
    return "transient"
  }
  if summary["subrole"] as? String == "AXStandardWindow" {
    return "standard"
  }
  if ["AXDialog", "AXSystemDialog"].contains(
    summary["subrole"] as? String ?? ""
  ) {
    return "dialog"
  }
  return "unknown"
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
  var compact: [String: Any] = [
    "category": category,
    "label": control["title"] ?? control["description"] ?? control["value"] ?? NSNull(),
    "point": control["point"] ?? control["center"] ?? NSNull(),
  ]
  if control["writable"] as? Bool == true {
    compact["writable"] = true
  }
  if control["pressable"] as? Bool == true {
    compact["pressable"] = true
  }
  return mcpPrunedJsonObject(compact)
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
  var metadata: [String: Any] = [
    "computerUse/source": source,
    "codex/imageDetail": source == "target-window" ? "high" : "auto",
  ]
  if let capturePhase = screenshot["capturePhase"] as? String {
    metadata["computerUse/capturePhase"] = capturePhase
  }
  return [
    "type": "image",
    "data": data,
    "mimeType": mimeType,
    "_meta": metadata,
  ]
}

let mcpResponseWriteLock = NSLock()

func writeMcpResponse(_ value: [String: Any]) {
  mcpResponseWriteLock.lock()
  defer { mcpResponseWriteLock.unlock() }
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

let scopeControllerMaxLeaseBytes = 64 * 1024
let scopeControllerStates = Set([
  "ready", "activating", "stopping", "stopped", "reconciliation",
])
let scopeCleanupPollDeadlineMs: Int64 = 30_000

func scopeTerminalTombstone(_ record: [String: Any]) -> [String: Any] {
  [
    "scopeRef": record["scopeRef"] ?? NSNull(),
    "stoppedAtMs": nowUnixTimestampMs(),
  ]
}

func scopeCleanupGuard(_ record: [String: Any]) throws -> [String: Any] {
  guard record["openCommitted"] as? Bool == true,
    let scopeRef = record["scopeRef"] as? String,
    let identity = record["identity"] as? [String: Any],
    number(record["openCommittedAtMs"]) != nil
  else {
    throw McpServerError(
      code: -32020,
      message: "Committed Computer Use cleanup evidence is incomplete"
    )
  }
  let source = record["source"] as? [String: Any]
  let now = nowUnixTimestampMs()
  return [
    "version": 1,
    "originalScopeRef": scopeRef,
    "status": "unresolved",
    "state": "pending",
    "identity": identity,
    "source": source as Any? ?? NSNull(),
    "sourceStatus": source == nil ? "unavailable" : "captured",
    "openCommittedAtMs": record["openCommittedAtMs"] as Any,
    "quitTakeover": record["quitTakeover"] as? Bool == true,
    "createdAtMs": now,
    "updatedAtMs": now,
    "pollDeadlineAtMs": now + scopeCleanupPollDeadlineMs,
    "pollingStatus": "active",
  ]
}

func scopeLeaseEnvelope(
  authority: [String: Any]?,
  terminalTombstone: [String: Any]?,
  cleanupGuard: [String: Any]?
) -> [String: Any] {
  [
    "version": 2,
    "authority": authority as Any? ?? NSNull(),
    "terminalTombstone": terminalTombstone as Any? ?? NSNull(),
    "cleanupGuard": cleanupGuard as Any? ?? NSNull(),
    "updatedAtMs": nowUnixTimestampMs(),
  ]
}

final class ScopeControllerRuntime {
  let leasePath: String
  let controllerGeneration: String
  private let lock = NSLock()
  private var lease: [String: Any]?
  private var terminalTombstone: [String: Any]?
  private var cleanupGuard: [String: Any]?
  private var recoveryError: String?
  private var watcherEstablished = false
  private var activeSession: McpComputerUseSession?
  private var activeTarget: McpTargetCapability?
  private var sourceLease: ForegroundSourceLease?
  private var cleanupTarget: McpTargetCapability?
  private var cleanupSource: ForegroundSourceLease?
  private var tombstoneScopeRef: String?
  private var watcherGeneration: UInt64 = 0
  private var cleanupWatcherGeneration: UInt64 = 0
  private var recoveredAuthority = false
  private let componentMacKey = SymmetricKey(size: .bits256)

  init(leasePath: String) {
    self.leasePath = leasePath
    self.controllerGeneration = scopeRandomCapability()
    do {
      if let loaded = try scopeLoadLease(path: leasePath) {
        if number(loaded["version"]).map(Int.init) == 2 {
          lease = loaded["authority"] as? [String: Any]
          terminalTombstone = loaded["terminalTombstone"] as? [String: Any]
          cleanupGuard = loaded["cleanupGuard"] as? [String: Any]
        } else if loaded["requestedStop"] as? Bool == true,
          loaded["openCommitted"] as? Bool == true,
          loaded["quitTakeover"] as? Bool == true,
          loaded["source"] is [String: Any] {
          let guardRecord = try scopeCleanupGuard(loaded)
          let tombstone = scopeTerminalTombstone(loaded)
          let migrated = scopeLeaseEnvelope(
            authority: nil,
            terminalTombstone: tombstone,
            cleanupGuard: guardRecord
          )
          try scopeWriteLease(path: leasePath, lease: migrated)
          terminalTombstone = tombstone
          cleanupGuard = guardRecord
        } else {
          lease = loaded
        }
      }
    } catch {
      recoveryError = "\(error)"
    }
    if lease != nil {
      recoveredAuthority = true
      recoverActiveScope()
    }
    if cleanupGuard != nil {
      recoverCleanupGuard()
    }
    watcherEstablished = true
  }

  private func recoverActiveScope() {
    guard let record = lease,
      let identity = record["identity"] as? [String: Any],
      let bundle = identity["bundleIdentifier"] as? String,
      let pid = number(identity["pid"]).map(pid_t.init),
      let startedAt = number(identity["processStartedAtMs"]).map(Int64.init),
      let windowId = number(identity["windowId"]).map(Int.init),
      let geometry = identity["geometry"] as? [String: Any]
    else {
      recoveryError = "Computer Use recovery lease identity is incomplete"
      return
    }
    let target = McpTargetCapability(
      processIdentifier: pid,
      processStartedAtMs: startedAt,
      bundleIdentifier: bundle,
      windowId: windowId,
      geometry: geometry,
      issuedAtMs: record["createdAtMs"] as? Int64 ?? 1,
      expiresAtMs: Int64.max
    )
    let session = McpComputerUseSession(
      id: "recovery-\(UUID().uuidString)",
      args: [
        "app": bundle,
        "pid": Int(pid),
        "windowId": windowId,
        "includeScreenshotData": false,
        "includePerception": true,
        "perceptionLimit": 80,
        "axDetail": "bounded",
      ]
    )
    activeTarget = target
    if record["openIntent"] as? Bool == true &&
      record["openCommitted"] as? Bool != true {
      var reconciled = record
      reconciled["state"] = "reconciliation"
      lease = reconciled
    }
    if let source = record["source"] as? [String: Any],
      let sourcePid = number(source["pid"]).map(pid_t.init),
      let sourceStartedAtMs = number(source["processStartedAtMs"]).map(Int64.init),
      let sourceBundle = source["bundleIdentifier"] as? String {
      let sourceWindowId = number(source["windowId"]).map(Int.init)
      let selection = sourceWindowId.flatMap {
        preferredWindow(pid: sourcePid, explicitWindowId: $0)
      }
      sourceLease = ForegroundSourceLease(
        processIdentifier: sourcePid,
        processStartedAtMs: sourceStartedAtMs,
        bundleIdentifier: sourceBundle,
        windowId: sourceWindowId,
        geometry: source["geometry"] as? [String: Double],
        element: selection?.element,
        identityKind: source["identityKind"] as? String ?? "application"
      )
    }
    if observeMcpSession(session, reason: "scope-recovery"),
      let observed = mcpExactBindingIdentity(session.observation) {
      session.bindingToken = record["scopeRef"] as? String
      session.bindingIdentity = observed
      activeSession = session
    }
    startScopeWatcher()
  }

  private func recoverCleanupGuard() {
    guard let guardRecord = cleanupGuard,
      let identity = guardRecord["identity"] as? [String: Any],
      let bundle = identity["bundleIdentifier"] as? String,
      let pid = number(identity["pid"]).map(pid_t.init),
      let startedAt = number(identity["processStartedAtMs"]).map(Int64.init),
      let windowId = number(identity["windowId"]).map(Int.init),
      let geometry = identity["geometry"] as? [String: Any],
      let pollingStatus = guardRecord["pollingStatus"] as? String
    else {
      recoveryError = "Computer Use cleanup guard identity is incomplete"
      return
    }
    cleanupTarget = McpTargetCapability(
      processIdentifier: pid,
      processStartedAtMs: startedAt,
      bundleIdentifier: bundle,
      windowId: windowId,
      geometry: geometry,
      issuedAtMs: guardRecord["createdAtMs"] as? Int64 ?? 1,
      expiresAtMs: Int64.max
    )
    if let source = guardRecord["source"] as? [String: Any],
      let sourcePid = number(source["pid"]).map(pid_t.init),
      let sourceStartedAtMs = number(source["processStartedAtMs"]).map(Int64.init),
      let sourceBundle = source["bundleIdentifier"] as? String {
      let sourceWindowId = number(source["windowId"]).map(Int.init)
      let selection = sourceWindowId.flatMap {
        preferredWindow(pid: sourcePid, explicitWindowId: $0)
      }
      cleanupSource = ForegroundSourceLease(
        processIdentifier: sourcePid,
        processStartedAtMs: sourceStartedAtMs,
        bundleIdentifier: sourceBundle,
        windowId: sourceWindowId,
        geometry: source["geometry"] as? [String: Double],
        element: selection?.element,
        identityKind: source["identityKind"] as? String ?? "application"
      )
    }
    if pollingStatus != "suspended" {
      startCleanupWatcher()
    }
  }

  func handle(operation: String, arguments: [String: Any]) throws -> [String: Any] {
    lock.lock()
    defer { lock.unlock() }
    switch operation {
    case "handshake":
      guard number(arguments["protocolVersion"]).map(Int.init) == 1 else {
        throw McpServerError(code: -32602, message: "Unsupported scope controller protocol")
      }
      return handshake()
    case "observe":
      return try observe(arguments)
    case "stop":
      return try requestStop(arguments, quitTakeover: false)
    case "prepareQuitTakeover":
      return try prepareQuitTakeover()
    case "prepareRestart":
      return [
        "blocked": leaseIsNonterminal,
        "admissionMode": leaseIsNonterminal ? "recovery-blocked" : "ready",
        "recovery": recoveryFact(),
        "cleanupHandoffDurable": !leaseIsNonterminal && cleanupGuard != nil,
        "cleanup": cleanupFact(),
      ]
    case "start", "act":
      if operation == "start" {
        return try startScope(arguments)
      }
      return try actScope(arguments)
    default:
      throw McpServerError(code: -32601, message: "Unsupported scope controller operation")
    }
  }

  private var leaseIsNonterminal: Bool {
    if recoveryError != nil {
      return true
    }
    guard let state = lease?["state"] as? String else {
      return false
    }
    return state != "stopped"
  }

  private func handshake() -> [String: Any] {
    [
      "protocolVersion": 1,
      "controllerGeneration": controllerGeneration,
      "admissionMode": leaseIsNonterminal ? "recovery-blocked" : "ready",
      "watcherEstablished": watcherEstablished,
      "recovery": recoveryFact(),
    ]
  }

  private func recoveryFact() -> Any {
    if let recoveryError = recoveryError {
      return [
        "status": "reconciliation",
        "reason": recoveryError,
        "leaseReadable": false,
      ]
    }
    guard let lease = lease else {
      if cleanupGuard != nil {
        return [
          "status": "cleanup-unresolved",
          "cleanup": cleanupFact(),
        ]
      }
      return NSNull()
    }
    return [
      "status": lease["state"] ?? "reconciliation",
      "scopeRef": lease["scopeRef"] ?? NSNull(),
      "requestedStop": lease["requestedStop"] ?? false,
      "quitTakeover": lease["quitTakeover"] ?? false,
      "openIntent": lease["openIntent"] ?? false,
      "openCommitted": lease["openCommitted"] ?? false,
      "updatedAtMs": lease["updatedAtMs"] ?? NSNull(),
      "cleanup": cleanupFact(),
    ]
  }

  private func cleanupFact() -> Any {
    guard let guardRecord = cleanupGuard else {
      return NSNull()
    }
    return [
      "status": guardRecord["status"] ?? "unresolved",
      "state": guardRecord["state"] ?? "reconciliation",
      "originalScopeRef": guardRecord["originalScopeRef"] ?? NSNull(),
      "sourceStatus": guardRecord["sourceStatus"] ?? "unavailable",
      "pollingStatus": guardRecord["pollingStatus"] ?? "active",
      "restorationPhase": guardRecord["restorationPhase"] ?? NSNull(),
      "restoration": guardRecord["restoration"] ?? NSNull(),
      "reason": guardRecord["reason"] ?? NSNull(),
      "quitTakeover": guardRecord["quitTakeover"] ?? false,
    ]
  }

  private func observe(_ arguments: [String: Any]) throws -> [String: Any] {
    let requested = try scopeRequiredRef(arguments)
    if requested == tombstoneScopeRef ||
      requested == terminalTombstone?["scopeRef"] as? String ||
      requested == cleanupGuard?["originalScopeRef"] as? String {
      return [
        "ok": true, "tool": "computer.observe", "status": "completed",
        "scopeRef": requested,
        "state": "stopped",
        "terminal": true,
        "actAllowed": false,
        "recoveryRequired": cleanupGuard != nil,
        "cleanup": cleanupFact(),
      ]
    }
    guard recoveryError == nil,
      let lease = lease,
      lease["scopeRef"] as? String == requested
    else {
      throw McpServerError(code: -32602, message: "Unknown or stale Computer Use scopeRef")
    }
    var result: [String: Any] = [
      "ok": true,
      "tool": "computer.observe",
      "status": "completed",
      "scopeRef": requested,
      "state": lease["state"] ?? "reconciliation",
      "recoveryOnly": recoveredAuthority || activeSession == nil,
      "actAllowed": !recoveredAuthority && activeSession != nil &&
        (lease["state"] as? String == "ready"),
      "foregroundDisabled": lease["foregroundDisabled"] as? Bool == true,
      "foreground": scopeForegroundFact(),
      "observation": activeSession?.observation as Any,
      "overlay": activeSession?.overlay as Any,
      "recovery": recoveryFact(),
      "cleanup": cleanupFact(),
    ]
    if let query = arguments["query"] as? String,
      !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
      let session = activeSession,
      let geometry = mcpWindowGeometry(session.bindingIdentity) {
      let matchResult = mcpFindText(
        query: query,
        maxMatches: boundedMcpInt(
          arguments["maxMatches"],
          fallback: 20,
          min: 1,
          max: 20
        ),
        session: session
      )
      result["query"] = query
      let matches = matchResult["matches"] as? [[String: Any]] ?? []
      result["matches"] = matches.compactMap { match -> [String: Any]? in
        guard let fingerprint = mcpElementPropertyFingerprint(
          match,
          windowGeometry: geometry
        ) else {
          return nil
        }
        var issued = match
        issued["componentRef"] = try? scopeEncodeComponentRef(
          fingerprint: fingerprint,
          generation: controllerGeneration,
          key: componentMacKey
        )
        return issued
      }
    }
    return result
  }

  private func startScope(_ arguments: [String: Any]) throws -> [String: Any] {
    let prepareForeground = arguments["prepareForeground"] as? Bool ?? false
    guard recoveryError == nil, !leaseIsNonterminal, activeSession == nil else {
      throw McpServerError(
        code: -32010,
        message: "Computer Use start is blocked by a nonterminal scope or recovery"
      )
    }
    if prepareForeground && cleanupGuard != nil {
      throw McpServerError(
        code: -32010,
        message: "Computer Use foreground activation is blocked by unresolved cleanup"
      )
    }
    let targetRef = try mcpRequiredString(arguments["targetRef"], "targetRef")
    let target = try mcpRequireTargetCapability(targetRef)
    let session = try mcpBoundSession(
      targetRef: targetRef,
      target: target,
      reason: "scope-start"
    )
    let scopeRef = scopeRandomCapability()
    let generation = scopeRandomCapability()
    let source = foregroundSourceLease()
    let center: [String: Double] = [
      "x": (number(target.geometry["x"]) ?? 0) +
        (number(target.geometry["width"]) ?? 0) / 2,
      "y": (number(target.geometry["y"]) ?? 0) +
        (number(target.geometry["height"]) ?? 0) / 2,
    ]
    session.status = prepareForeground ? "activating" : "ready"
    var record: [String: Any] = [
      "version": 1,
      "generation": generation,
      "scopeRef": scopeRef,
      "identity": [
        "bundleIdentifier": target.bundleIdentifier,
        "pid": Int(target.processIdentifier),
        "processStartedAtMs": target.processStartedAtMs,
        "windowId": target.windowId,
        "geometry": target.geometry,
      ],
      "source": scopeSourceFact(source),
      "openIntent": false,
      "openCommitted": false,
      "requestedStop": false,
      "quitTakeover": false,
      "foregroundDisabled": cleanupGuard != nil,
      "state": prepareForeground ? "activating" : "ready",
      "foreground": [
        "status": prepareForeground ? "pending" : "not-requested",
      ],
      "createdAtMs": nowUnixTimestampMs(),
      "updatedAtMs": nowUnixTimestampMs(),
    ]
    try persistScopeLease(record)
    lease = record
    recoveredAuthority = false
    activeSession = session
    activeTarget = target
    sourceLease = source
    tombstoneScopeRef = nil
    let published = mcpPublishOverlay(
      session,
      point: center,
      actionType: "scope-start",
      actionState: session.status,
      method: "scope",
      recordMovement: false
    )
    guard published["visible"] as? Bool == true else {
      mcpDestroyOverlay(session)
      record["state"] = "stopped"
      record["updatedAtMs"] = nowUnixTimestampMs()
      try persistScopeLease(record)
      try removeTerminalScopeLease(record)
      lease = nil
      activeSession = nil
      activeTarget = nil
      sourceLease = nil
      throw McpServerError(code: -32014, message: "Computer Use scope overlay could not be published")
    }
    if prepareForeground {
      record["openIntent"] = true
      record["openIntentAtMs"] = nowUnixTimestampMs()
      record["updatedAtMs"] = nowUnixTimestampMs()
      do {
        try persistScopeLease(record)
      } catch {
        mcpDestroyOverlay(session)
        record["state"] = "reconciliation"
        lease = record
        startScopeWatcher()
        throw McpServerError(
          code: -32020,
          message: "Computer Use activation intent persistence failed; scope requires reconciliation: \(scopeRef)"
        )
      }
      lease = record
      let process = Process()
      process.executableURL = URL(fileURLWithPath: "/usr/bin/open")
      guard let exactApplication = liveRunningApplications().first(where: {
        $0.processIdentifier == target.processIdentifier &&
          $0.bundleIdentifier == target.bundleIdentifier &&
          mcpProcessStartedAtMs($0) == target.processStartedAtMs
      }) else {
        record["state"] = "stopped"
        record["openOutcome"] = "target-stale-before-spawn"
        record["updatedAtMs"] = nowUnixTimestampMs()
        mcpDestroyOverlay(session)
        do {
          try persistScopeLease(record)
          try removeTerminalScopeLease(record)
        } catch {
          var reconciled = lease ?? record
          reconciled["state"] = "reconciliation"
          reconciled["targetStaleBeforeSpawn"] = true
          reconciled["updatedAtMs"] = nowUnixTimestampMs()
          lease = reconciled
          recoveredAuthority = true
          startScopeWatcher()
          throw error
        }
        tombstoneScopeRef = scopeRef
        activeSession = nil
        activeTarget = nil
        sourceLease = nil
        lease = nil
        throw McpServerError(
          code: -32012,
          message: "Computer Use target became stale before activation"
        )
      }
      process.arguments = exactApplication.bundleURL.map { [$0.path] } ??
        ["-b", target.bundleIdentifier]
      do {
        try process.run()
      } catch {
        record["state"] = "stopped"
        record["openOutcome"] = "spawn-failed"
        record["openError"] = "\(error)"
        record["updatedAtMs"] = nowUnixTimestampMs()
        try persistScopeLease(record)
        mcpDestroyOverlay(session)
        tombstoneScopeRef = scopeRef
        activeSession = nil
        activeTarget = nil
        sourceLease = nil
        lease = nil
        try removeTerminalScopeLease(record)
        throw McpServerError(
          code: -32011,
          message: "Computer Use activation request could not be started"
        )
      }
      record["openCommitted"] = true
      record["openCommittedAtMs"] = nowUnixTimestampMs()
      record["openRequestPid"] = Int(process.processIdentifier)
      record["openOutcome"] = "spawned"
      record["updatedAtMs"] = nowUnixTimestampMs()
      do {
        try persistScopeLease(record)
        lease = record
      } catch {
        record["state"] = "reconciliation"
        lease = record
        startScopeWatcher()
        throw McpServerError(
          code: -32020,
          message: "Computer Use activation was issued but commitment persistence is ambiguous; scopeRef=\(scopeRef)"
        )
      }
      startScopeWatcher()
    }
    return [
      "ok": true,
      "tool": "computer.start",
      "status": "completed",
      "scopeRef": scopeRef,
      "state": record["state"] as Any,
      "foreground": record["foreground"] as Any,
      "overlay": session.overlay,
      "openIntent": record["openIntent"] as Any,
      "openCommitted": record["openCommitted"] as Any,
      "foregroundDisabled": record["foregroundDisabled"] as Any,
      "cleanup": cleanupFact(),
    ]
  }

  private func actScope(_ arguments: [String: Any]) throws -> [String: Any] {
    let requested = try scopeRequiredRef(arguments)
    guard recoveryError == nil,
      let currentLease = lease,
      currentLease["scopeRef"] as? String == requested,
      currentLease["state"] as? String == "ready",
      !recoveredAuthority,
      let session = activeSession,
      let target = activeTarget
    else {
      throw McpServerError(code: -32010, message: "Computer Use scope is not act-enabled")
    }
    let actions = try mcpActions(
      arguments,
      allowComponentRefSelector: true
    )
    let foregroundDisabled = currentLease["foregroundDisabled"] as? Bool == true
    if foregroundDisabled {
      let unsafe = actions.first { action in
        guard let type = action["type"] as? String else {
          return true
        }
        return scopeActionRequiresForeground(type) ||
          !["setText", "selectText"].contains(type) ||
          !(action["componentRef"] is String) ||
          action["query"] != nil
      }
      if unsafe != nil {
        throw McpServerError(
          code: -32013,
          message: "Unresolved foreground cleanup permits only freshly component-bound Accessibility text actions"
        )
      }
    }
    guard observeMcpSession(session, reason: "scope-act") else {
      throw McpServerError(code: -32012, message: "Computer Use scope target is stale")
    }
    let needsForeground = actions.contains {
      guard let type = $0["type"] as? String else { return false }
      return scopeActionRequiresForeground(type)
    }
    if needsForeground && !scopeExactForeground(target) {
      throw McpServerError(
        code: -32013,
        message: "Foreground input requires an exact-ready Computer Use scope"
      )
    }
    let prepared = try actions.map { action -> ([String: Any], [String: Any]) in
      var resolvedAction = action
      var componentFingerprint: [String: Any]?
      if let componentRef = action["componentRef"] as? String {
        componentFingerprint = try scopeDecodeComponentRef(
          componentRef,
          expectedGeneration: controllerGeneration,
          key: componentMacKey
        )
        resolvedAction.removeValue(forKey: "componentRef")
        if resolvedAction["query"] == nil {
          guard let query = scopeComponentQuery(componentFingerprint) else {
            throw McpServerError(
              code: -32602,
              message: "The referenced Accessibility component has no stable semantic selector"
            )
          }
          resolvedAction["query"] = query
        }
      }
      let prepared = try mcpPrepareBoundAction(
        resolvedAction,
        target: target,
        session: session
      )
      var guardFact = prepared.1
      guardFact["expiresAtMs"] = Int64.max
      if let componentFingerprint = componentFingerprint,
        let geometry = mcpWindowGeometry(session.bindingIdentity),
        let candidates = (session.observation?["perception"] as? [String: Any])?[
          "accessibilityElements"
        ] as? [[String: Any]],
        let unique = scopeUniqueComponent(
          fingerprint: componentFingerprint,
          candidates: candidates,
          geometry: geometry
        ) {
        guardFact["element"] = unique
        guardFact["elementGeometry"] = geometry
      } else if componentFingerprint != nil {
        throw McpServerError(
          code: -32602,
          message: "The referenced Accessibility component is stale or ambiguous"
        )
      }
      return (prepared.0, guardFact)
    }
    var steps: [[String: Any]] = []
    for item in prepared {
      let step = try mcpRunAction(
        item.0,
        session: session,
        bindingGuard: item.1,
        postActionVisualMode: "auto",
        foregroundSource: nil,
        restoreForegroundAtEnd: false,
        allowForegroundActivation: false
      )
      steps.append(step)
      if step["status"] as? String != "completed" {
        break
      }
    }
    return [
      "ok": steps.count == actions.count &&
        steps.allSatisfy { $0["status"] as? String == "completed" },
      "tool": "computer.act",
      "status": steps.count == actions.count ? "completed" : "stopped",
      "scopeRef": requested,
      "state": "ready",
      "steps": steps,
      "overlay": session.overlay,
      "foreground": scopeForegroundFact(),
      "foregroundDisabled": foregroundDisabled,
      "cleanup": cleanupFact(),
    ]
  }

  private func requestStop(
    _ arguments: [String: Any],
    quitTakeover: Bool
  ) throws -> [String: Any] {
    let requested = try scopeRequiredRef(arguments)
    if requested == tombstoneScopeRef ||
      requested == terminalTombstone?["scopeRef"] as? String ||
      requested == cleanupGuard?["originalScopeRef"] as? String {
      return [
        "ok": true, "tool": "computer.stop", "status": "completed",
        "scopeRef": requested,
        "state": "stopped",
        "terminal": true,
        "idempotent": true,
        "recoveryRequired": cleanupGuard != nil,
        "cleanup": cleanupFact(),
      ]
    }
    guard recoveryError == nil,
      var current = lease,
      current["scopeRef"] as? String == requested
    else {
      throw McpServerError(code: -32602, message: "Unknown or stale Computer Use scopeRef")
    }
    current["requestedStop"] = true
    current["requestedStopAtMs"] = nowUnixTimestampMs()
    current["updatedAtMs"] = nowUnixTimestampMs()
    if quitTakeover {
      current["quitTakeover"] = true
    }
    let committed = current["openCommitted"] as? Bool == true
    let targetAlreadyArrived = current["state"] as? String == "ready"
    let manualSwitchAfterArrival = committed && targetAlreadyArrived &&
      activeTarget.map { !scopeExactForeground($0) } == true
    current["state"] = "stopped"
    activeSession.map { mcpDestroyOverlay($0) }
    let tombstone = scopeTerminalTombstone(current)
    let nextCleanup =
      committed && !manualSwitchAfterArrival
        ? try scopeCleanupGuard(current)
        : cleanupGuard
    do {
      try persistEnvelope(
        authority: nil,
        tombstone: tombstone,
        cleanup: nextCleanup
      )
    } catch {
      current["state"] = "reconciliation"
      lease = current
      recoveredAuthority = true
      recoveryError = "\(error)"
      if let mutation = error as? ScopeLeaseMutationError {
        throw McpServerError(code: -32020, message: mutation.message)
      }
      throw error
    }
    lease = nil
    terminalTombstone = tombstone
    tombstoneScopeRef = requested
    activeSession = nil
    activeTarget = nil
    sourceLease = nil
    watcherGeneration &+= 1
    if nextCleanup != nil && cleanupGuard == nil {
      cleanupGuard = nextCleanup
      recoverCleanupGuard()
    }
    return [
      "ok": true,
      "tool": "computer.stop",
      "status": "completed",
      "scopeRef": requested,
      "state": "stopped",
      "terminal": true,
      "quitTakeover": quitTakeover,
      "recoveryRequired": nextCleanup != nil,
      "cleanup": cleanupFact(),
    ]
  }

  private func prepareQuitTakeover() throws -> [String: Any] {
    guard recoveryError == nil else {
      return [
        "flushed": false,
        "takeoverAcknowledged": false,
        "takeoverDurable": false,
        "terminal": false,
        "recovery": recoveryFact(),
      ]
    }
    guard let scopeRef = lease?["scopeRef"] as? String else {
      return [
        "flushed": true,
        "takeoverAcknowledged": true,
        "takeoverDurable": true,
        "terminal": true,
        "recoveryRequired": cleanupGuard != nil,
        "cleanup": cleanupFact(),
      ]
    }
    var result = try requestStop(["scopeRef": scopeRef], quitTakeover: true)
    if result["terminal"] as? Bool != true,
      var current = lease,
      let target = activeTarget,
      scopeExactForeground(target) {
      current["restorationPhase"] = "planned"
      current["state"] = "reconciliation"
      current["updatedAtMs"] = nowUnixTimestampMs()
      try persistScopeLease(current)
      lease = current
      let restoration = restoreSourceAfterBoundAction(
        original: sourceLease,
        targetPid: target.processIdentifier,
        targetWindowId: target.windowId
      )
      current["restoration"] = restoration
      current["updatedAtMs"] = nowUnixTimestampMs()
      if scopeRestorationIsTerminal(restoration) {
        current["restorationPhase"] = "completed"
        current["state"] = "stopped"
        try persistScopeLease(current)
        try removeTerminalScopeLease(current)
        tombstoneScopeRef = scopeRef
        lease = nil
        activeSession = nil
        activeTarget = nil
        sourceLease = nil
        watcherGeneration &+= 1
        result["state"] = "stopped"
        result["terminal"] = true
      } else {
        current["restorationPhase"] = "failed"
        current["state"] = "reconciliation"
        try persistScopeLease(current)
        lease = current
        result["state"] = "reconciliation"
        result["terminal"] = false
      }
      result["restoration"] = restoration
    }
    result["flushed"] = true
    result["takeoverAcknowledged"] = true
    result["takeoverDurable"] = true
    result["recoveryRequired"] = cleanupGuard != nil
    return result
  }

  private func scopeForegroundFact() -> [String: Any] {
    guard let target = activeTarget else {
      return ["status": "recovery"]
    }
    return [
      "status": scopeExactForeground(target) ? "exact" : "background",
    ]
  }

  private func scopeExactForeground(_ target: McpTargetCapability) -> Bool {
    guard let app = liveRunningApplications().first(where: {
      $0.processIdentifier == target.processIdentifier &&
        $0.bundleIdentifier == target.bundleIdentifier &&
        mcpProcessStartedAtMs($0) == target.processStartedAtMs
    }) else {
      return false
    }
    return exactForegroundRecipient(target: app, windowId: target.windowId).ok
  }

  private func cleanupTargetIdentityIsFresh(
    _ target: McpTargetCapability
  ) -> Bool {
    liveRunningApplications().contains {
      $0.processIdentifier == target.processIdentifier &&
        $0.bundleIdentifier == target.bundleIdentifier &&
        mcpProcessStartedAtMs($0) == target.processStartedAtMs
    }
  }

  private func persistScopeLease(_ record: [String: Any]) throws {
    do {
      try scopeWriteLease(
        path: leasePath,
        lease: scopeLeaseEnvelope(
          authority: record,
          terminalTombstone: terminalTombstone,
          cleanupGuard: cleanupGuard
        )
      )
    } catch let error as ScopeLeaseMutationError
      where error.phase == .afterRename {
      var reconciled = record
      reconciled["state"] = "reconciliation"
      reconciled["persistenceAmbiguity"] = "after-rename"
      reconciled["updatedAtMs"] = nowUnixTimestampMs()
      lease = reconciled
      recoveredAuthority = true
      throw McpServerError(code: -32020, message: error.message)
    }
  }

  private func removeTerminalScopeLease(_ record: [String: Any]) throws {
    let tombstone = scopeTerminalTombstone(record)
    do {
      try scopeWriteLease(
        path: leasePath,
        lease: scopeLeaseEnvelope(
          authority: nil,
          terminalTombstone: tombstone,
          cleanupGuard: cleanupGuard
        )
      )
      terminalTombstone = tombstone
    } catch let error as ScopeLeaseMutationError
      where error.phase == .afterRename {
      var reconciled = record
      reconciled["state"] = "reconciliation"
      reconciled["terminalCleanupAmbiguity"] = "after-rename"
      reconciled["updatedAtMs"] = nowUnixTimestampMs()
      lease = reconciled
      recoveredAuthority = true
      throw McpServerError(code: -32020, message: error.message)
    }
  }

  private func persistEnvelope(
    authority: [String: Any]?,
    tombstone: [String: Any]?,
    cleanup: [String: Any]?
  ) throws {
    try scopeWriteLease(
      path: leasePath,
      lease: scopeLeaseEnvelope(
        authority: authority,
        terminalTombstone: tombstone,
        cleanupGuard: cleanup
      )
    )
  }

  private func startCleanupWatcher() {
    cleanupWatcherGeneration &+= 1
    let generation = cleanupWatcherGeneration
    scheduleCleanupWatcher(generation: generation, delayMs: 100)
  }

  private func scheduleCleanupWatcher(generation: UInt64, delayMs: Int) {
    DispatchQueue.global(qos: .utility).asyncAfter(
      deadline: .now() + .milliseconds(delayMs)
    ) { [weak self] in
      guard let self = self else { return }
      self.lock.lock()
      defer { self.lock.unlock() }
      guard self.cleanupWatcherGeneration == generation,
        var guardRecord = self.cleanupGuard,
        let target = self.cleanupTarget
      else {
        return
      }
      func suspend(_ reason: String) {
        guardRecord["state"] = "reconciliation"
        guardRecord["status"] = "unresolved"
        guardRecord["pollingStatus"] = "suspended"
        guardRecord["reason"] = reason
        guardRecord["updatedAtMs"] = nowUnixTimestampMs()
        do {
          try self.persistEnvelope(
            authority: self.lease,
            tombstone: self.terminalTombstone,
            cleanup: guardRecord
          )
          self.cleanupGuard = guardRecord
        } catch {
          self.recoveryError = "\(error)"
        }
      }
      if !self.cleanupTargetIdentityIsFresh(target) {
        suspend("target-identity-stale")
        return
      }
      if nowUnixTimestampMs() >=
        (number(guardRecord["pollDeadlineAtMs"]).map(Int64.init) ?? 0) {
        suspend("expired-unobserved")
        return
      }
      if self.scopeExactForeground(target) {
        guardRecord["state"] = "restoring"
        guardRecord["restorationPhase"] = "planned"
        guardRecord["updatedAtMs"] = nowUnixTimestampMs()
        do {
          try self.persistEnvelope(
            authority: self.lease,
            tombstone: self.terminalTombstone,
            cleanup: guardRecord
          )
          self.cleanupGuard = guardRecord
        } catch {
          self.recoveryError = "\(error)"
          return
        }
        guard self.cleanupTargetIdentityIsFresh(target),
          self.scopeExactForeground(target)
        else {
          suspend("target-changed-before-restoration")
          return
        }
        let restoration = restoreSourceAfterBoundAction(
          original: self.cleanupSource,
          targetPid: target.processIdentifier,
          targetWindowId: target.windowId
        )
        guardRecord["restoration"] = restoration
        guardRecord["updatedAtMs"] = nowUnixTimestampMs()
        if scopeRestorationIsTerminal(restoration) {
          guardRecord["status"] = "completed"
          guardRecord["state"] = "completed"
          guardRecord["restorationPhase"] = "completed"
          do {
            var nextAuthority = self.lease
            nextAuthority?["foregroundDisabled"] = false
            try self.persistEnvelope(
              authority: nextAuthority,
              tombstone: self.terminalTombstone,
              cleanup: nil
            )
            self.lease = nextAuthority
            self.cleanupGuard = nil
            self.cleanupTarget = nil
            self.cleanupSource = nil
            self.cleanupWatcherGeneration &+= 1
          } catch {
            guardRecord["status"] = "unresolved"
            guardRecord["state"] = "reconciliation"
            guardRecord["restorationPhase"] = "failed"
            guardRecord["reason"] = "cleanup-completion-persistence-failed"
            self.cleanupGuard = guardRecord
            self.recoveryError = "\(error)"
          }
        } else {
          guardRecord["status"] = "unresolved"
          guardRecord["state"] = "reconciliation"
          guardRecord["restorationPhase"] = "failed"
          guardRecord["pollingStatus"] = "suspended"
          guardRecord["reason"] = "source-restoration-unconfirmed"
          do {
            try self.persistEnvelope(
              authority: self.lease,
              tombstone: self.terminalTombstone,
              cleanup: guardRecord
            )
            self.cleanupGuard = guardRecord
          } catch {
            self.recoveryError = "\(error)"
          }
        }
        return
      }
      let next = min(2_000, max(100, delayMs * 2))
      self.scheduleCleanupWatcher(generation: generation, delayMs: next)
    }
  }

  private func startScopeWatcher() {
    watcherGeneration &+= 1
    let generation = watcherGeneration
    scheduleScopeWatcher(generation: generation, delayMs: 100)
  }

  private func scheduleScopeWatcher(generation: UInt64, delayMs: Int) {
    DispatchQueue.global(qos: .utility).asyncAfter(
      deadline: .now() + .milliseconds(delayMs)
    ) { [weak self] in
      guard let self = self else { return }
      self.lock.lock()
      defer { self.lock.unlock() }
      guard self.watcherGeneration == generation,
        var current = self.lease,
        let target = self.activeTarget
      else {
        return
      }
      let exact = self.scopeExactForeground(target)
      let requestedStop = current["requestedStop"] as? Bool == true
      if current["state"] as? String == "reconciliation" && !requestedStop {
        let next = min(2_000, max(100, delayMs * 2))
        self.scheduleScopeWatcher(generation: generation, delayMs: next)
        return
      }
      let restorationPlanned =
        current["restorationPhase"] as? String == "planned"
      if requestedStop &&
        (exact || restorationPlanned ||
          current["restoration"] as? [String: Any] != nil) {
        if current["restoration"] as? [String: Any] == nil &&
          !restorationPlanned {
          current["restorationPhase"] = "planned"
          current["state"] = "reconciliation"
          current["updatedAtMs"] = nowUnixTimestampMs()
          do {
            try self.persistScopeLease(current)
            self.lease = current
          } catch {
            self.lease = current
            let next = min(2_000, max(100, delayMs * 2))
            self.scheduleScopeWatcher(generation: generation, delayMs: next)
            return
          }
        }
        let restoration = current["restoration"] as? [String: Any] ??
          restoreSourceAfterBoundAction(
            original: self.sourceLease,
            targetPid: target.processIdentifier,
            targetWindowId: target.windowId
          )
        current["restoration"] = restoration
        let terminal = scopeRestorationIsTerminal(restoration)
        current["restorationPhase"] = terminal ? "completed" : "failed"
        current["state"] = terminal ? "stopped" : "reconciliation"
        current["updatedAtMs"] = nowUnixTimestampMs()
        do {
          try self.persistScopeLease(current)
          guard terminal else {
            self.lease = current
            let next = min(2_000, max(100, delayMs * 2))
            self.scheduleScopeWatcher(generation: generation, delayMs: next)
            return
          }
          try self.removeTerminalScopeLease(current)
          self.tombstoneScopeRef = current["scopeRef"] as? String
          self.lease = nil
          self.activeSession = nil
          self.activeTarget = nil
          self.sourceLease = nil
          self.watcherGeneration &+= 1
        } catch {
          current["state"] = "reconciliation"
          self.lease = current
          let next = min(2_000, max(100, delayMs * 2))
          self.scheduleScopeWatcher(generation: generation, delayMs: next)
        }
        return
      }
      if exact && !requestedStop {
        current["state"] = "ready"
        current["foreground"] = ["status": "exact"]
        current["updatedAtMs"] = nowUnixTimestampMs()
        do {
          try self.persistScopeLease(current)
          self.lease = current
        } catch {
          current["state"] = "reconciliation"
          self.lease = current
        }
      } else if current["state"] as? String == "ready" {
        current["foreground"] = ["status": "background"]
        current["updatedAtMs"] = nowUnixTimestampMs()
        do {
          try self.persistScopeLease(current)
          self.lease = current
        } catch {
          current["state"] = "reconciliation"
          self.lease = current
        }
      }
      let next = min(2_000, max(100, delayMs * 2))
      self.scheduleScopeWatcher(generation: generation, delayMs: next)
    }
  }
}

func scopeComponentQuery(_ fingerprint: [String: Any]?) -> String? {
  guard let fingerprint = fingerprint else {
    return nil
  }
  for key in ["title", "description", "value"] {
    if let value = fingerprint[key] as? String {
      let normalized = value.trimmingCharacters(in: .whitespacesAndNewlines)
      if !normalized.isEmpty {
        return normalized
      }
    }
  }
  return nil
}

func scopeRestorationIsTerminal(_ restoration: [String: Any]) -> Bool {
  if restoration["status"] as? String == "completed" {
    return true
  }
  return restoration["status"] as? String == "skipped" &&
    restoration["reason"] as? String == "target-was-original-foreground"
}

func scopeSourceFact(_ source: ForegroundSourceLease?) -> Any {
  guard let source = source else { return NSNull() }
  return [
    "bundleIdentifier": source.bundleIdentifier,
    "pid": Int(source.processIdentifier),
    "processStartedAtMs": source.processStartedAtMs,
    "windowId": source.windowId as Any,
    "geometry": source.geometry as Any,
    "identityKind": source.identityKind,
  ]
}

let scopeComponentRefPrefix = "cua-component-v1."
let scopeComponentRefTtlMs: Int64 = 60_000

func scopeEncodeComponentRef(
  fingerprint: [String: Any],
  generation: String,
  key: SymmetricKey,
  issuedAtMs: Int64 = nowUnixTimestampMs()
) throws -> String {
  let payload: [String: Any] = [
    "version": 1,
    "generation": generation,
    "issuedAtMs": issuedAtMs,
    "expiresAtMs": issuedAtMs + scopeComponentRefTtlMs,
    "fingerprint": fingerprint,
  ]
  let canonical = try scopeCanonicalComponentPayload(payload)
  let signature = Data(HMAC<SHA256>.authenticationCode(
    for: canonical,
    using: key
  ))
  let payloadData = try JSONSerialization.data(
    withJSONObject: payload,
    options: [.sortedKeys]
  )
  return scopeComponentRefPrefix +
    mcpTargetRefBase64UrlEncode(payloadData) + "." +
    mcpTargetRefBase64UrlEncode(signature)
}

func scopeDecodeComponentRef(
  _ token: String,
  expectedGeneration: String,
  key: SymmetricKey,
  nowMs: Int64 = nowUnixTimestampMs()
) throws -> [String: Any] {
  guard token.hasPrefix(scopeComponentRefPrefix) else {
    throw McpServerError(code: -32602, message: "Malformed Computer Use componentRef")
  }
  let encoded = String(token.dropFirst(scopeComponentRefPrefix.count))
    .split(separator: ".", omittingEmptySubsequences: false)
  guard encoded.count == 2,
    let payloadData = mcpTargetRefBase64UrlDecode(String(encoded[0])),
    let signature = mcpTargetRefBase64UrlDecode(String(encoded[1])),
    signature.count == 32,
    let payload = try? JSONSerialization.jsonObject(
      with: payloadData
    ) as? [String: Any],
    Set(payload.keys) == Set([
      "version", "generation", "issuedAtMs", "expiresAtMs", "fingerprint",
    ]),
    number(payload["version"]).map(Int.init) == 1,
    payload["generation"] as? String == expectedGeneration,
    let issuedAtMs = number(payload["issuedAtMs"]).map(Int64.init),
    let expiresAtMs = number(payload["expiresAtMs"]).map(Int64.init),
    expiresAtMs - issuedAtMs == scopeComponentRefTtlMs,
    issuedAtMs <= nowMs + 5_000,
    expiresAtMs >= nowMs,
    let fingerprint = payload["fingerprint"] as? [String: Any]
  else {
    throw McpServerError(
      code: -32602,
      message: "Forged, stale, or malformed Computer Use componentRef"
    )
  }
  let canonical = try scopeCanonicalComponentPayload(payload)
  guard HMAC<SHA256>.isValidAuthenticationCode(
    signature,
    authenticating: canonical,
    using: key
  ) else {
    throw McpServerError(code: -32602, message: "Forged Computer Use componentRef")
  }
  return fingerprint
}

func scopeCanonicalComponentPayload(
  _ payload: [String: Any]
) throws -> Data {
  guard let version = number(payload["version"]).map(Int64.init),
    let generation = payload["generation"] as? String,
    let issuedAtMs = number(payload["issuedAtMs"]).map(Int64.init),
    let expiresAtMs = number(payload["expiresAtMs"]).map(Int64.init),
    let fingerprint = payload["fingerprint"] as? [String: Any],
    let bounds = fingerprint["relativeBounds"] as? [String: Any]
  else {
    throw McpServerError(code: -32602, message: "Invalid componentRef payload")
  }
  var result = Data()
  func appendInt(_ value: Int64) {
    var encoded = value.bigEndian
    withUnsafeBytes(of: &encoded) { result.append(contentsOf: $0) }
  }
  func appendString(_ value: String?) {
    let bytes = Data((value ?? "").utf8)
    appendInt(Int64(bytes.count))
    result.append(bytes)
  }
  func appendDouble(_ value: Any?) throws {
    guard let exact = number(value), exact.isFinite else {
      throw McpServerError(code: -32602, message: "Invalid componentRef numeric field")
    }
    var bits = exact.bitPattern.bigEndian
    withUnsafeBytes(of: &bits) { result.append(contentsOf: $0) }
  }
  appendInt(version)
  appendString(generation)
  appendInt(issuedAtMs)
  appendInt(expiresAtMs)
  appendString(fingerprint["role"] as? String)
  appendString(fingerprint["subrole"] as? String)
  appendString(fingerprint["title"] as? String)
  appendString(fingerprint["value"] as? String)
  appendString(fingerprint["description"] as? String)
  appendInt(fingerprint["writable"] as? Bool == true ? 1 : 0)
  appendInt(fingerprint["pressable"] as? Bool == true ? 1 : 0)
  try appendDouble(bounds["x"])
  try appendDouble(bounds["y"])
  try appendDouble(bounds["width"])
  try appendDouble(bounds["height"])
  return result
}

func scopeUniqueComponent(
  fingerprint: [String: Any],
  candidates: [[String: Any]],
  geometry: [String: Any]
) -> [String: Any]? {
  let matches = candidates.filter {
    guard let candidate = mcpElementPropertyFingerprint(
      $0,
      windowGeometry: geometry
    ) else {
      return false
    }
    guard let expectedData = try? scopeCanonicalFingerprint(fingerprint),
      let candidateData = try? scopeCanonicalFingerprint(candidate)
    else {
      return false
    }
    return expectedData == candidateData
  }
  return matches.count == 1 ? matches[0] : nil
}

func scopeCanonicalFingerprint(_ fingerprint: [String: Any]) throws -> Data {
  try scopeCanonicalComponentPayload([
    "version": 1,
    "generation": "",
    "issuedAtMs": 0,
    "expiresAtMs": scopeComponentRefTtlMs,
    "fingerprint": fingerprint,
  ])
}

func runScopeController(leasePath: String) {
  let runtime = ScopeControllerRuntime(leasePath: leasePath)
  while let line = readLine(strippingNewline: true) {
    guard line.utf8.count <= 256 * 1024,
      let data = line.data(using: .utf8),
      let request = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
      let id = request["id"] as? String,
      !id.isEmpty,
      id.count <= 128,
      let operation = request["operation"] as? String,
      let arguments = request["arguments"] as? [String: Any]
    else {
      writeScopeControllerResponse([
        "id": NSNull(),
        "ok": false,
        "code": "invalid-request",
        "error": "Invalid scope controller request",
      ])
      continue
    }
    do {
      let result = try runtime.handle(operation: operation, arguments: arguments)
      writeScopeControllerResponse(["id": id, "ok": true, "result": result])
    } catch let error as McpServerError {
      writeScopeControllerResponse([
        "id": id,
        "ok": false,
        "code": error.code,
        "error": error.message,
      ])
    } catch {
      writeScopeControllerResponse([
        "id": id,
        "ok": false,
        "code": "scope-controller-error",
        "error": "\(error)",
      ])
    }
  }
}

func writeScopeControllerResponse(_ response: [String: Any]) {
  guard let data = try? JSONSerialization.data(
    withJSONObject: mcpJsonValue(response),
    options: []
  ) else {
    return
  }
  FileHandle.standardOutput.write(data)
  FileHandle.standardOutput.write(Data([10]))
}

func scopeRequiredRef(_ arguments: [String: Any]) throws -> String {
  guard let value = arguments["scopeRef"] as? String,
    scopeCapabilityData(value) != nil
  else {
    throw McpServerError(code: -32602, message: "scopeRef must be a 256-bit capability")
  }
  return value
}

func scopeRandomCapability() -> String {
  var bytes = [UInt8](repeating: 0, count: 32)
  precondition(SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess)
  return Data(bytes).base64EncodedString()
    .replacingOccurrences(of: "+", with: "-")
    .replacingOccurrences(of: "/", with: "_")
    .replacingOccurrences(of: "=", with: "")
}

func scopeCapabilityData(_ value: String) -> Data? {
  guard value.count == 43,
    value.range(of: #"^[A-Za-z0-9_-]{43}$"#, options: .regularExpression) != nil
  else {
    return nil
  }
  var base64 = value
    .replacingOccurrences(of: "-", with: "+")
    .replacingOccurrences(of: "_", with: "/")
  base64.append("=")
  guard let data = Data(base64Encoded: base64), data.count == 32 else {
    return nil
  }
  return data
}

func scopeLoadLease(path: String) throws -> [String: Any]? {
  let descriptor = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW)
  if descriptor < 0 {
    if errno == ENOENT {
      return nil
    }
    throw McpServerError(code: -32020, message: "Could not safely open Computer Use scope lease")
  }
  defer { close(descriptor) }
  var info = stat()
  guard fstat(descriptor, &info) == 0 else {
    throw McpServerError(code: -32020, message: "Could not inspect Computer Use scope lease")
  }
  guard (info.st_mode & S_IFMT) == S_IFREG,
    info.st_uid == getuid(),
    (info.st_mode & 0o077) == 0,
    info.st_size >= 0,
    info.st_size <= scopeControllerMaxLeaseBytes
  else {
    throw McpServerError(code: -32020, message: "Computer Use scope lease is unsafe")
  }
  var data = Data()
  var buffer = [UInt8](repeating: 0, count: 4096)
  while true {
    let count = Darwin.read(descriptor, &buffer, buffer.count)
    if count == 0 {
      break
    }
    if count < 0 && errno == EINTR {
      continue
    }
    guard count > 0,
      data.count + count <= scopeControllerMaxLeaseBytes
    else {
      throw McpServerError(code: -32020, message: "Computer Use scope lease is unreadable")
    }
    data.append(contentsOf: buffer.prefix(count))
  }
  guard data.count <= scopeControllerMaxLeaseBytes,
    let lease = try JSONSerialization.jsonObject(with: data) as? [String: Any]
  else {
    throw McpServerError(code: -32020, message: "Computer Use scope lease is corrupt")
  }
  try scopeValidateLease(lease)
  return lease
}

func scopeValidateLease(_ lease: [String: Any]) throws {
  if number(lease["version"]).map(Int.init) == 2 {
    guard let authorityValue = lease["authority"],
      authorityValue is NSNull || authorityValue is [String: Any],
      let tombstoneValue = lease["terminalTombstone"],
      tombstoneValue is NSNull || tombstoneValue is [String: Any],
      let cleanupValue = lease["cleanupGuard"],
      cleanupValue is NSNull || cleanupValue is [String: Any],
      number(lease["updatedAtMs"]) != nil
    else {
      throw McpServerError(code: -32020, message: "Computer Use scope envelope is invalid")
    }
    let authority = lease["authority"] as? [String: Any]
    let tombstone = lease["terminalTombstone"] as? [String: Any]
    let cleanup = lease["cleanupGuard"] as? [String: Any]
    if let authority {
      try scopeValidateAuthorityRecord(authority)
    }
    if let tombstone {
      guard let scopeRef = tombstone["scopeRef"] as? String,
        scopeCapabilityData(scopeRef) != nil,
        number(tombstone["stoppedAtMs"]) != nil
      else {
        throw McpServerError(code: -32020, message: "Computer Use terminal tombstone is invalid")
      }
    }
    if let cleanup {
      let sourceStatus = cleanup["sourceStatus"] as? String
      let sourceValue = cleanup["source"]
      let source = sourceValue as? [String: Any]
      let sourceIsValid =
        sourceStatus == "unavailable" && sourceValue is NSNull ||
        sourceStatus == "captured" &&
          sourceValue is [String: Any] &&
          source?["bundleIdentifier"] is String &&
          number(source?["pid"]) != nil &&
          number(source?["processStartedAtMs"]) != nil &&
          source?["identityKind"] is String
      guard number(cleanup["version"]).map(Int.init) == 1,
        let originalScopeRef = cleanup["originalScopeRef"] as? String,
        scopeCapabilityData(originalScopeRef) != nil,
        cleanup["status"] as? String == "unresolved",
        ["pending", "restoring", "reconciliation"].contains(
          cleanup["state"] as? String ?? ""
        ),
        let identity = cleanup["identity"] as? [String: Any],
        identity["bundleIdentifier"] is String,
        number(identity["pid"]) != nil,
        number(identity["processStartedAtMs"]) != nil,
        number(identity["windowId"]) != nil,
        identity["geometry"] is [String: Any],
        sourceIsValid,
        number(cleanup["openCommittedAtMs"]) != nil,
        cleanup["quitTakeover"] is Bool,
        number(cleanup["createdAtMs"]) != nil,
        number(cleanup["updatedAtMs"]) != nil,
        number(cleanup["pollDeadlineAtMs"]) != nil,
        ["active", "suspended"].contains(
          cleanup["pollingStatus"] as? String ?? ""
        ),
        authority?["scopeRef"] as? String != originalScopeRef
      else {
        throw McpServerError(code: -32020, message: "Computer Use cleanup guard is invalid")
      }
      if let authority,
        authority["foregroundDisabled"] as? Bool != true {
        throw McpServerError(
          code: -32020,
          message: "Computer Use authority must disable foreground while cleanup is unresolved"
        )
      }
    }
    return
  }
  try scopeValidateAuthorityRecord(lease)
}

func scopeValidateAuthorityRecord(_ lease: [String: Any]) throws {
  guard number(lease["version"]).map(Int.init) == 1,
    let generation = lease["generation"] as? String,
    scopeCapabilityData(generation) != nil,
    let scopeRef = lease["scopeRef"] as? String,
    scopeCapabilityData(scopeRef) != nil,
    let state = lease["state"] as? String,
    scopeControllerStates.contains(state),
    lease["openIntent"] is Bool,
    lease["openCommitted"] is Bool,
    lease["requestedStop"] is Bool,
    number(lease["createdAtMs"]) != nil,
    number(lease["updatedAtMs"]) != nil
  else {
    throw McpServerError(code: -32020, message: "Computer Use scope lease schema is invalid")
  }
}

enum ScopeLeaseMutationPhase {
  case afterRename
  case afterUnlink
}

struct ScopeLeaseMutationError: Error {
  let phase: ScopeLeaseMutationPhase
  let message: String
}

func scopeWriteLease(path: String, lease: [String: Any]) throws {
  try scopeValidateLease(lease)
  let parent = URL(fileURLWithPath: path).deletingLastPathComponent().path
  var parentInfo = stat()
  guard lstat(parent, &parentInfo) == 0,
    (parentInfo.st_mode & S_IFMT) == S_IFDIR,
    parentInfo.st_uid == getuid(),
    (parentInfo.st_mode & 0o077) == 0
  else {
    throw McpServerError(code: -32020, message: "Computer Use scope lease parent is unsafe")
  }
  let data = try JSONSerialization.data(withJSONObject: mcpJsonValue(lease), options: [.sortedKeys])
  guard data.count <= scopeControllerMaxLeaseBytes else {
    throw McpServerError(code: -32020, message: "Computer Use scope lease is too large")
  }
  let temporary = "\(path).tmp.\(getpid()).\(UUID().uuidString)"
  try scopeInjectLeaseFault("temp-open")
  let descriptor = open(temporary, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, S_IRUSR | S_IWUSR)
  guard descriptor >= 0 else {
    throw McpServerError(code: -32020, message: "Could not create Computer Use scope lease")
  }
  var succeeded = false
  defer {
    close(descriptor)
    if !succeeded {
      unlink(temporary)
    }
  }
  try scopeInjectLeaseFault("write")
  guard writeAll(data, to: descriptor) else {
    throw McpServerError(code: -32020, message: "Could not persist Computer Use scope lease")
  }
  try scopeInjectLeaseFault("file-fsync")
  guard fsync(descriptor) == 0 else {
    throw McpServerError(code: -32020, message: "Could not durably flush Computer Use scope lease")
  }
  try scopeInjectLeaseFault("rename")
  guard rename(temporary, path) == 0 else {
    throw McpServerError(code: -32020, message: "Could not atomically replace Computer Use scope lease")
  }
  succeeded = true
  do {
    try scopeSyncLeaseDirectory(parent)
  } catch {
    throw ScopeLeaseMutationError(
      phase: .afterRename,
      message: "Computer Use scope lease was replaced but directory durability is ambiguous: \(error)"
    )
  }
}

func scopeRemoveTerminalLease(path: String) throws {
  try scopeInjectLeaseFault("unlink")
  let result = unlink(path)
  if result != 0 && errno != ENOENT {
    throw McpServerError(code: -32020, message: "Could not remove terminal Computer Use scope lease")
  }
  let parent = URL(fileURLWithPath: path).deletingLastPathComponent().path
  do {
    try scopeInjectLeaseFault("after-unlink-parent-fsync")
  } catch {
    throw ScopeLeaseMutationError(
      phase: .afterUnlink,
      message: "Injected terminal Computer Use scope lease removal durability ambiguity"
    )
  }
  do {
    try scopeSyncLeaseDirectory(parent)
  } catch {
    throw ScopeLeaseMutationError(
      phase: .afterUnlink,
      message: "Terminal Computer Use scope lease removal durability is ambiguous: \(error)"
    )
  }
}

func scopeSyncLeaseDirectory(_ parent: String) throws {
  try scopeInjectLeaseFault("parent-open")
  let descriptor = open(parent, O_RDONLY | O_DIRECTORY | O_CLOEXEC)
  guard descriptor >= 0 else {
    throw McpServerError(code: -32020, message: "Could not open Computer Use scope lease directory")
  }
  defer { close(descriptor) }
  try scopeInjectLeaseFault("parent-fsync")
  guard fsync(descriptor) == 0 else {
    throw McpServerError(code: -32020, message: "Could not durably flush Computer Use scope lease directory")
  }
}

func scopeInjectLeaseFault(_ stage: String) throws {
  let configured = ProcessInfo.processInfo.environment[
    "MORPHEUS_COMPUTER_USE_SCOPE_LEASE_FAULT"
  ]
  guard configured == stage else {
    return
  }
  throw McpServerError(
    code: -32020,
    message: "Injected Computer Use scope lease \(stage) failure"
  )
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
      "name": "computer.inventory",
      "description": "List operable application windows and issue short-lived opaque targetRef capabilities. PID, bundle id, window id, titles, and bounds are audit facts only; subsequent calls use targetRef.",
      "annotations": [
        "readOnlyHint": true,
        "destructiveHint": false,
        "openWorldHint": false,
      ],
      "inputSchema": objectSchema([
        "app": stringSchema("Optional app name or bundle identifier filter."),
        "bundle": stringSchema("Optional exact bundle identifier filter."),
        "windowId": integerSchema("Optional exact window id filter.", 1, Int.max),
      ]),
    ],
    [
      "name": "computer.observe",
      "description": "Observe exactly one targetRef or scopeRef and return current bounded Accessibility and exact-window visual facts. The result is audit data, not an action capability. An optional query returns current text matches.",
      "annotations": [
        "readOnlyHint": true,
        "destructiveHint": false,
        "openWorldHint": false,
      ],
      "inputSchema": objectSchema([
        "targetRef": stringSchema("Opaque target capability returned by computer.inventory."),
        "scopeRef": stringSchema("Opaque scope capability returned by computer.start."),
        "query": stringSchema("Optional visible text query evaluated against this observation."),
        "maxMatches": integerSchema("Maximum matches to return, from 1 to 20.", 1, 20),
      ]),
    ],
    [
      "name": "computer.start",
      "description": "Create the single global Computer Use scope for one exact target. The scope immediately publishes a persistent exact-window frame and virtual cursor. Foreground preparation is explicit and asynchronous.",
      "annotations": [
        "readOnlyHint": false,
        "destructiveHint": false,
        "openWorldHint": true,
      ],
      "inputSchema": objectSchema([
        "targetRef": stringSchema("Opaque target capability returned by computer.inventory."),
        "prepareForeground": booleanSchema("When true, commit one asynchronous app activation request."),
      ], required: ["targetRef"]),
    ],
    [
      "name": "computer.act",
      "description": "Run one action or bounded sequential batch in an existing Computer Use scope. Accessibility-safe actions may run while backgrounded; foreground input requires exact-ready foreground proof. The call never implicitly activates an app and never moves the system cursor.",
      "annotations": [
        "readOnlyHint": false,
        "destructiveHint": true,
        "openWorldHint": true,
      ],
      "inputSchema": objectSchema([
        "scopeRef": stringSchema("Opaque 256-bit scope capability returned by computer.start."),
        "action": ["type": "object", "description": "One typed Computer Use action. Use stable query selectors or coordinates; elementIndex is not supported.", "additionalProperties": true],
        "actions": [
          "type": "array",
          "description": "A non-empty sequential batch of typed Computer Use actions.",
          "items": ["type": "object", "additionalProperties": true],
          "minItems": 1,
          "maxItems": maxMcpBatchActions,
        ],
      ], required: ["scopeRef"]),
    ],
    [
      "name": "computer.stop",
      "description": "Idempotently stop a Computer Use scope. Overlay and new dispatch stop immediately; any committed late activation remains owned until restoration or reconciliation completes.",
      "annotations": [
        "readOnlyHint": false,
        "destructiveHint": false,
        "openWorldHint": true,
      ],
      "inputSchema": objectSchema([
        "scopeRef": stringSchema("Opaque scope capability returned by computer.start."),
      ], required: ["scopeRef"]),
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

#if !COMPUTER_USE_LIBRARY
if CommandLine.arguments.count == 2 && CommandLine.arguments[1] == "mcp-server" {
  runMcpServer()
  exit(0)
}

if CommandLine.arguments.count == 4 &&
  CommandLine.arguments[1] == "scope-controller" &&
  CommandLine.arguments[2] == "--lease-path" &&
  CommandLine.arguments[3].hasPrefix("/") {
  runScopeController(leasePath: CommandLine.arguments[3])
  exit(0)
}

json(["ok": false, "error": "Unsupported Root Worker Computer Use entrypoint"])
exit(1)
#endif
