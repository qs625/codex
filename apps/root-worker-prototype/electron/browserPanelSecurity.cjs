const {
  browserTargetCandidate,
  isAllowedBrowserProtocol,
} = require("./browserUrlTarget.cjs");

function normalizeBrowserTarget(target) {
  if (typeof target !== "string" || !target.trim()) {
    return { ok: false, reason: "Enter a URL to open." };
  }

  const trimmed = target.trim();
  const candidate = browserTargetCandidate(trimmed);

  let parsed;
  try {
    parsed = new URL(candidate);
  } catch {
    return { ok: false, reason: "Enter a valid URL." };
  }
  if (!isAllowedBrowserProtocol(parsed.protocol)) {
    return {
      ok: false,
      reason: "Only HTTP, HTTPS, and approved local documents can be opened.",
    };
  }

  return { ok: true, url: parsed.toString() };
}

function browserNavigationDecision(target) {
  const normalized = normalizeBrowserTarget(target);
  if (!normalized.ok) {
    return {
      allow: false,
      reason: normalized.reason,
    };
  }
  return {
    allow: true,
    url: normalized.url,
  };
}

function browserPopupTargetAllowed(target) {
  const normalized = normalizeBrowserTarget(target);
  if (!normalized.ok) {
    return normalized;
  }
  if (new URL(normalized.url).protocol === "file:") {
    return {
      ok: false,
      reason: "Web content cannot open local files in a new Browser tab.",
    };
  }
  return normalized;
}

function normalizeBrowserDebugTarget(target) {
  if (typeof target === "string" && target.trim() === "about:blank") {
    return { ok: true, url: null };
  }
  return normalizeBrowserTarget(target);
}

function browserNavigationEventDecision(event, targetDetails) {
  return browserNavigationDecision(browserNavigationEventTarget(event, targetDetails));
}

function browserNavigationEventTarget(event, targetDetails) {
  if (typeof targetDetails === "string") {
    return targetDetails;
  }
  if (targetDetails && typeof targetDetails.url === "string") {
    return targetDetails.url;
  }
  if (event && typeof event.url === "string") {
    return event.url;
  }
  return null;
}

module.exports = {
  browserNavigationDecision,
  browserNavigationEventDecision,
  browserNavigationEventTarget,
  browserPopupTargetAllowed,
  normalizeBrowserDebugTarget,
  normalizeBrowserTarget,
};
