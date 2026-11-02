#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <node_api.h>
#include <pthread.h>
#include <unistd.h>

#include <cmath>
#include <string>

namespace {

struct Geometry {
  double x;
  double y;
  double width;
  double height;
};

struct WindowFact {
  pid_t pid;
  std::string bundle;
  CGWindowID window_id;
  Geometry geometry;
};

bool GetNamed(napi_env env, napi_value object, const char* name, napi_value* value) {
  bool present = false;
  return napi_has_named_property(env, object, name, &present) == napi_ok &&
    present &&
    napi_get_named_property(env, object, name, value) == napi_ok;
}

bool ReadString(napi_env env, napi_value value, std::string* output) {
  size_t length = 0;
  if (napi_get_value_string_utf8(env, value, nullptr, 0, &length) != napi_ok ||
      length == 0 || length > 255) {
    return false;
  }
  std::string result(length + 1, '\0');
  size_t written = 0;
  if (napi_get_value_string_utf8(
        env,
        value,
        result.data(),
        result.size(),
        &written
      ) != napi_ok || written != length) {
    return false;
  }
  result.resize(length);
  *output = std::move(result);
  return true;
}

bool ReadInt(napi_env env, napi_value value, int64_t* output) {
  return napi_get_value_int64(env, value, output) == napi_ok;
}

bool ReadDouble(napi_env env, napi_value value, double* output) {
  return napi_get_value_double(env, value, output) == napi_ok &&
    std::isfinite(*output);
}

bool ReadGeometry(napi_env env, napi_value value, Geometry* geometry) {
  napi_value x;
  napi_value y;
  napi_value width;
  napi_value height;
  return GetNamed(env, value, "x", &x) &&
    GetNamed(env, value, "y", &y) &&
    GetNamed(env, value, "width", &width) &&
    GetNamed(env, value, "height", &height) &&
    ReadDouble(env, x, &geometry->x) &&
    ReadDouble(env, y, &geometry->y) &&
    ReadDouble(env, width, &geometry->width) &&
    ReadDouble(env, height, &geometry->height) &&
    geometry->width > 0 &&
    geometry->height > 0;
}

bool ReadWindowFact(napi_env env, napi_value value, WindowFact* fact) {
  napi_value pid;
  napi_value bundle;
  napi_value window_id;
  napi_value geometry;
  int64_t raw_pid = 0;
  int64_t raw_window_id = 0;
  return GetNamed(env, value, "processIdentifier", &pid) &&
    GetNamed(env, value, "bundleIdentifier", &bundle) &&
    GetNamed(env, value, "windowId", &window_id) &&
    GetNamed(env, value, "geometry", &geometry) &&
    ReadInt(env, pid, &raw_pid) &&
    raw_pid > 0 &&
    raw_pid <= INT32_MAX &&
    ReadString(env, bundle, &fact->bundle) &&
    ReadInt(env, window_id, &raw_window_id) &&
    raw_window_id > 0 &&
    raw_window_id <= UINT32_MAX &&
    ReadGeometry(env, geometry, &fact->geometry) &&
    ((fact->pid = static_cast<pid_t>(raw_pid)),
      (fact->window_id = static_cast<CGWindowID>(raw_window_id)),
      true);
}

bool GeometryMatches(NSDictionary* bounds, const Geometry& expected) {
  if (![bounds isKindOfClass:[NSDictionary class]]) {
    return false;
  }
  CGRect actual = CGRectZero;
  if (!CGRectMakeWithDictionaryRepresentation(
        (__bridge CFDictionaryRef)bounds,
        &actual
      )) {
    return false;
  }
  return actual.origin.x == expected.x &&
    actual.origin.y == expected.y &&
    actual.size.width == expected.width &&
    actual.size.height == expected.height;
}

bool WindowMatches(const WindowFact& fact) {
  CFArrayRef raw = CGWindowListCopyWindowInfo(
    kCGWindowListOptionIncludingWindow,
    fact.window_id
  );
  if (raw == nullptr) {
    return false;
  }
  NSArray* windows = CFBridgingRelease(raw);
  if (windows.count != 1) {
    return false;
  }
  NSDictionary* window = windows.firstObject;
  NSNumber* owner_pid = window[(id)kCGWindowOwnerPID];
  NSNumber* window_id = window[(id)kCGWindowNumber];
  NSNumber* onscreen = window[(id)kCGWindowIsOnscreen];
  return owner_pid.intValue == fact.pid &&
    window_id.unsignedIntValue == fact.window_id &&
    onscreen.boolValue &&
    GeometryMatches(window[(id)kCGWindowBounds], fact.geometry);
}

bool AXFocusedWindowGeometryMatches(const WindowFact& fact) {
  AXUIElementRef application = AXUIElementCreateApplication(fact.pid);
  if (application == nullptr) {
    return false;
  }
  CFTypeRef focused = nullptr;
  AXError focused_error = AXUIElementCopyAttributeValue(
    application,
    kAXFocusedWindowAttribute,
    &focused
  );
  CFRelease(application);
  if (focused_error != kAXErrorSuccess || focused == nullptr ||
      CFGetTypeID(focused) != AXUIElementGetTypeID()) {
    if (focused != nullptr) {
      CFRelease(focused);
    }
    return false;
  }
  CFTypeRef position_value = nullptr;
  CFTypeRef size_value = nullptr;
  bool ok =
    AXUIElementCopyAttributeValue(
      static_cast<AXUIElementRef>(focused),
      kAXPositionAttribute,
      &position_value
    ) == kAXErrorSuccess &&
    AXUIElementCopyAttributeValue(
      static_cast<AXUIElementRef>(focused),
      kAXSizeAttribute,
      &size_value
    ) == kAXErrorSuccess;
  CGPoint position = CGPointZero;
  CGSize size = CGSizeZero;
  ok = ok &&
    position_value != nullptr &&
    size_value != nullptr &&
    CFGetTypeID(position_value) == AXValueGetTypeID() &&
    CFGetTypeID(size_value) == AXValueGetTypeID() &&
    AXValueGetValue(
      (AXValueRef)position_value,
      static_cast<AXValueType>(kAXValueCGPointType),
      &position
    ) &&
    AXValueGetValue(
      (AXValueRef)size_value,
      static_cast<AXValueType>(kAXValueCGSizeType),
      &size
    ) &&
    position.x == fact.geometry.x &&
    position.y == fact.geometry.y &&
    size.width == fact.geometry.width &&
    size.height == fact.geometry.height;
  if (position_value != nullptr) {
    CFRelease(position_value);
  }
  if (size_value != nullptr) {
    CFRelease(size_value);
  }
  CFRelease(focused);
  return ok;
}

bool ExactForegroundWindowMatches(const WindowFact& fact) {
  if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier !=
        fact.pid ||
      !WindowMatches(fact) ||
      !AXFocusedWindowGeometryMatches(fact)) {
    return false;
  }
  CFArrayRef raw = CGWindowListCopyWindowInfo(
    kCGWindowListOptionOnScreenOnly,
    kCGNullWindowID
  );
  if (raw == nullptr) {
    return false;
  }
  NSArray* windows = CFBridgingRelease(raw);
  NSUInteger matching_geometry_count = 0;
  CGWindowID front_source_window_id = 0;
  for (NSDictionary* window in windows) {
    NSNumber* owner_pid = window[(id)kCGWindowOwnerPID];
    NSNumber* layer = window[(id)kCGWindowLayer];
    if (owner_pid.intValue != fact.pid || layer.intValue != 0) {
      continue;
    }
    if (front_source_window_id == 0) {
      front_source_window_id =
        [window[(id)kCGWindowNumber] unsignedIntValue];
    }
    if (GeometryMatches(window[(id)kCGWindowBounds], fact.geometry)) {
      matching_geometry_count += 1;
    }
  }
  return front_source_window_id == fact.window_id &&
    matching_geometry_count == 1;
}

NSRunningApplication* ResolveApplication(const WindowFact& fact) {
  NSRunningApplication* application =
    [NSRunningApplication runningApplicationWithProcessIdentifier:fact.pid];
  if (application == nil ||
      application.terminated ||
      application.activationPolicy != NSApplicationActivationPolicyRegular ||
      application.bundleIdentifier == nil ||
      ![application.bundleIdentifier
        isEqualToString:[NSString stringWithUTF8String:fact.bundle.c_str()]]) {
    return nil;
  }
  return application;
}

napi_value StringValue(napi_env env, const char* value) {
  napi_value result;
  napi_create_string_utf8(env, value, NAPI_AUTO_LENGTH, &result);
  return result;
}

void SetString(napi_env env, napi_value object, const char* name, const char* value) {
  napi_set_named_property(env, object, name, StringValue(env, value));
}

void SetBool(napi_env env, napi_value object, const char* name, bool value) {
  napi_value result;
  napi_get_boolean(env, value, &result);
  napi_set_named_property(env, object, name, result);
}

void SetInt(napi_env env, napi_value object, const char* name, int64_t value) {
  napi_value result;
  napi_create_int64(env, value, &result);
  napi_set_named_property(env, object, name, result);
}

napi_value Result(
  napi_env env,
  bool ok,
  const char* code,
  const WindowFact* source = nullptr,
  const WindowFact* target = nullptr
) {
  napi_value result;
  napi_create_object(env, &result);
  SetBool(env, result, "ok", ok);
  SetString(env, result, "code", code);
  if (source != nullptr) {
    napi_value source_value;
    napi_create_object(env, &source_value);
    SetInt(env, source_value, "processIdentifier", source->pid);
    SetInt(env, source_value, "windowId", source->window_id);
    napi_set_named_property(env, result, "source", source_value);
  }
  if (target != nullptr) {
    napi_value target_value;
    napi_create_object(env, &target_value);
    SetInt(env, target_value, "processIdentifier", target->pid);
    SetInt(env, target_value, "windowId", target->window_id);
    napi_set_named_property(env, result, "target", target_value);
  }
  return result;
}

bool ReadRequest(
  napi_env env,
  napi_callback_info info,
  WindowFact* source,
  WindowFact* target
) {
  size_t argc = 1;
  napi_value argv[1];
  if (napi_get_cb_info(env, info, &argc, argv, nullptr, nullptr) != napi_ok ||
      argc != 1) {
    return false;
  }
  napi_value source_value;
  napi_value target_value;
  return GetNamed(env, argv[0], "source", &source_value) &&
    GetNamed(env, argv[0], "target", &target_value) &&
    ReadWindowFact(env, source_value, source) &&
    ReadWindowFact(env, target_value, target);
}

napi_value CooperativeActivate(napi_env env, napi_callback_info info) {
  @autoreleasepool {
    if (pthread_main_np() == 0) {
      return Result(env, false, "activation-main-thread-required");
    }
    WindowFact source;
    WindowFact target;
    if (!ReadRequest(env, info, &source, &target)) {
      return Result(env, false, "activation-request-invalid");
    }
    if (source.pid != getpid() || source.pid == target.pid) {
      return Result(env, false, "activation-source-identity-mismatch");
    }
    NSApplication* source_application = NSApplication.sharedApplication;
    NSRunningApplication* current = NSRunningApplication.currentApplication;
    NSRunningApplication* target_application = ResolveApplication(target);
    if (!source_application.active ||
        current.processIdentifier != source.pid ||
        current.bundleIdentifier == nil ||
        ![current.bundleIdentifier
          isEqualToString:[NSString stringWithUTF8String:source.bundle.c_str()]] ||
        target_application == nil ||
        !ExactForegroundWindowMatches(source) ||
        !WindowMatches(target)) {
      return Result(env, false, "activation-exact-fact-mismatch");
    }
    if (@available(macOS 14.0, *)) {
      [source_application yieldActivationToApplication:target_application];
      BOOL allowed = [target_application
        activateFromApplication:current
        options:NSApplicationActivateAllWindows];
      if (!allowed) {
        bool yield_cancelled = false;
        if (source_application.active &&
            ExactForegroundWindowMatches(source)) {
          [source_application activate];
          yield_cancelled =
            source_application.active &&
            ExactForegroundWindowMatches(source);
        }
        return Result(
          env,
          false,
          yield_cancelled
            ? "activation-cooperative-request-rejected-yield-cancelled"
            : "activation-cooperative-request-rejected-yield-unreconciled",
          &source,
          &target
        );
      }
      return Result(env, true, "activation-cooperative-request-accepted", &source, &target);
    }
    return Result(env, false, "activation-cooperative-api-unavailable");
  }
}

napi_value RestoreSource(napi_env env, napi_callback_info info) {
  @autoreleasepool {
    if (pthread_main_np() == 0) {
      return Result(env, false, "activation-main-thread-required");
    }
    WindowFact source;
    WindowFact target;
    if (!ReadRequest(env, info, &source, &target)) {
      return Result(env, false, "activation-request-invalid");
    }
    if (source.pid != getpid() || source.pid == target.pid) {
      return Result(env, false, "activation-source-identity-mismatch");
    }
    NSApplication* source_application = NSApplication.sharedApplication;
    NSRunningApplication* target_application = ResolveApplication(target);
    if (target_application == nil ||
        !ExactForegroundWindowMatches(target) ||
        !WindowMatches(source) ||
        !WindowMatches(target)) {
      return Result(env, false, "restore-exact-fact-mismatch");
    }
    if (@available(macOS 14.0, *)) {
      [source_application activate];
      bool restored =
        source_application.active &&
        ExactForegroundWindowMatches(source);
      return Result(
        env,
        restored,
        restored ? "restore-verified" : "restore-request-unverified",
        &source,
        &target
      );
    }
    return Result(env, false, "activation-cooperative-api-unavailable");
  }
}

napi_value CurrentApplicationBundleIdentifier(
  napi_env env,
  napi_callback_info info
) {
  @autoreleasepool {
    if (pthread_main_np() == 0) {
      return StringValue(env, "");
    }
    NSString* bundle_identifier =
      NSRunningApplication.currentApplication.bundleIdentifier;
    if (bundle_identifier == nil || bundle_identifier.length == 0) {
      return StringValue(env, "");
    }
    napi_value result;
    napi_create_string_utf8(
      env,
      bundle_identifier.UTF8String,
      NAPI_AUTO_LENGTH,
      &result
    );
    return result;
  }
}

napi_value Initialize(napi_env env, napi_value exports) {
  napi_property_descriptor properties[] = {
    {
      "currentApplicationBundleIdentifier",
      nullptr,
      CurrentApplicationBundleIdentifier,
      nullptr,
      nullptr,
      nullptr,
      napi_default,
      nullptr,
    },
    {
      "cooperativeActivateExistingTarget",
      nullptr,
      CooperativeActivate,
      nullptr,
      nullptr,
      nullptr,
      napi_default,
      nullptr,
    },
    {
      "restoreSourceApplication",
      nullptr,
      RestoreSource,
      nullptr,
      nullptr,
      nullptr,
      napi_default,
      nullptr,
    },
  };
  napi_define_properties(
    env,
    exports,
    sizeof(properties) / sizeof(properties[0]),
    properties
  );
  return exports;
}

}  // namespace

NAPI_MODULE(NODE_GYP_MODULE_NAME, Initialize)
