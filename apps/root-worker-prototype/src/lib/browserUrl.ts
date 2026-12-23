import "../i18n/catalogs/browser";
import { getTranslator } from "../i18n";
import {
  browserTargetCandidate,
  isAllowedBrowserProtocol,
} from "../../electron/browserUrlTarget.cjs";
type BrowserUrlResult =
  | {
      ok: true;
      url: string;
    }
  | {
      ok: false;
      reason: string;
    };

export function normalizeBrowserUrl(input: string): BrowserUrlResult {
  const trimmed = input.trim();
  if (!trimmed) {
    return { ok: false, reason: getTranslator("browser")("enterUrl") };
  }

  const candidate = browserTargetCandidate(trimmed);

  let parsed: URL;
  try {
    parsed = new URL(candidate);
  } catch {
    return { ok: false, reason: getTranslator("browser")("validUrl") };
  }
  if (!isAllowedBrowserProtocol(parsed.protocol)) {
    return {
      ok: false,
      reason: getTranslator("browser")("protocol"),
    };
  }

  return { ok: true, url: parsed.toString() };
}
