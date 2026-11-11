import { configT } from "../i18n/catalogs/config";
export const ANDROID_CONNECTION_PAYLOAD_TYPE = "morpheus.androidConnection";
const ANDROID_CONNECTION_PAYLOAD_VERSION = 1;

type AndroidConnectionPayload = {
  type: typeof ANDROID_CONNECTION_PAYLOAD_TYPE;
  version: typeof ANDROID_CONNECTION_PAYLOAD_VERSION;
  endpoint: string;
  token?: string;
};

type AndroidConnectionPayloadSource =
  | { kind: "json"; text: string }
  | { kind: "uri"; text: string }
  | { kind: "endpoint"; endpoint: string };

type AndroidConnectionPayloadFields = {
  endpoint: string;
  token?: string;
};

function normalizeAndroidConnectionEndpoint(endpoint: string) {
  return endpoint.trim();
}

export function validateAndroidConnectionEndpoint(endpoint: string) {
  const normalized = normalizeAndroidConnectionEndpoint(endpoint);
  if (!normalized) {
    return configT("enterAWsOrWssEndpoint");
  }
  if (/\s/.test(normalized)) {
    return configT("endpointCannotContainWhitespace");
  }
  try {
    const url = new URL(normalized);
    return url.protocol === "ws:" || url.protocol === "wss:"
      ? null
      : configT("endpointMustStartWithWsOrWss");
  } catch {
    return configT("endpointMustBeAValidWsOrWssUrl");
  }
}

export function buildAndroidConnectionPayload({
  endpoint,
  token,
}: {
  endpoint: string;
  token: string;
}) {
  return JSON.stringify(
    buildAndroidConnectionPayloadObject({
      endpoint,
      token,
    }),
  );
}

export function parseAndroidConnectionPayload(
  raw: string,
): AndroidConnectionPayload {
  const source = classifyAndroidConnectionPayloadSource(raw);
  switch (source.kind) {
    case "json":
      return parseJsonConnectionPayload(source.text);
    case "uri":
      return parseUriConnectionPayload(source.text);
    case "endpoint":
      return normalizePayload(source.endpoint, undefined);
  }
}

function classifyAndroidConnectionPayloadSource(
  raw: string,
): AndroidConnectionPayloadSource {
  const text = raw.trim();
  if (!text) {
    throw new Error(configT("connectionQrIsEmpty"));
  }
  if (text.startsWith("{")) {
    return { kind: "json", text };
  }
  if (text.startsWith("morpheus://")) {
    return { kind: "uri", text };
  }
  if (!validateAndroidConnectionEndpoint(text)) {
    return { kind: "endpoint", endpoint: text };
  }
  throw new Error(configT("connectionQrMustBeAMorpheusConnectionPayload"));
}

function parseJsonConnectionPayload(text: string): AndroidConnectionPayload {
  const payload = parseJsonPayloadRecord(text);
  if (payload.type !== ANDROID_CONNECTION_PAYLOAD_TYPE) {
    throw new Error(configT("connectionQrIsNotAMorpheusAndroidPayload"));
  }
  if (payload.version !== ANDROID_CONNECTION_PAYLOAD_VERSION) {
    throw new Error(configT("connectionQrPayloadVersionIsNotSupported"));
  }
  if (typeof payload.endpoint !== "string") {
    throw new Error(configT("connectionQrPayloadIsMissingAnEndpoint"));
  }
  if (payload.token !== undefined && typeof payload.token !== "string") {
    throw new Error(configT("connectionQrTokenMustBeAString"));
  }
  return normalizePayload(payload.endpoint, payload.token);
}

function parseJsonPayloadRecord(text: string): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error(configT("connectionQrContainsInvalidJson"));
  }
  if (!parsed || typeof parsed !== "object") {
    throw new Error(configT("connectionQrPayloadMustBeAnObject"));
  }
  return parsed as Record<string, unknown>;
}

function parseUriConnectionPayload(text: string): AndroidConnectionPayload {
  const url = parseConnectionUri(text);
  if (url.protocol !== "morpheus:" || url.hostname !== "connect") {
    throw new Error(configT("connectionUriIsNotAMorpheusConnectUri"));
  }
  const endpoint = url.searchParams.get("endpoint");
  if (!endpoint) {
    throw new Error(configT("connectionUriIsMissingAnEndpoint"));
  }
  return normalizePayload(endpoint, url.searchParams.get("token") ?? undefined);
}

function parseConnectionUri(text: string): URL {
  try {
    return new URL(text);
  } catch {
    throw new Error(configT("connectionUriIsInvalid"));
  }
}

function normalizePayload(endpoint: string, token: string | undefined) {
  const normalizedEndpoint = normalizeAndroidConnectionEndpoint(endpoint);
  const endpointError = validateAndroidConnectionEndpoint(normalizedEndpoint);
  if (endpointError) {
    throw new Error(endpointError);
  }
  return buildAndroidConnectionPayloadObject({
    endpoint: normalizedEndpoint,
    token: token ?? "",
  });
}

function buildAndroidConnectionPayloadObject({
  endpoint,
  token,
}: AndroidConnectionPayloadFields): AndroidConnectionPayload {
  const normalizedEndpoint = normalizeAndroidConnectionEndpoint(endpoint);
  const normalizedToken = token?.trim() ?? "";
  return {
    type: ANDROID_CONNECTION_PAYLOAD_TYPE,
    version: ANDROID_CONNECTION_PAYLOAD_VERSION,
    endpoint: normalizedEndpoint,
    ...(normalizedToken ? { token: normalizedToken } : {}),
  };
}
