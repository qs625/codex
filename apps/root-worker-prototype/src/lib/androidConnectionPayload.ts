import { configT } from "../i18n/catalogs/config";
export const ANDROID_CONNECTION_PAYLOAD_TYPE = "morpheus.androidConnection";
const ANDROID_CONNECTION_PAYLOAD_VERSION = 1;

type AndroidConnectionPayload = {
  type: typeof ANDROID_CONNECTION_PAYLOAD_TYPE;
  version: typeof ANDROID_CONNECTION_PAYLOAD_VERSION;
  endpoint: string;
  token?: string;
};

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
