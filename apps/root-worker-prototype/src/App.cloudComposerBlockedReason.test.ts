import test from "node:test";
import assert from "node:assert/strict";

import { readSource, sourceSlice } from "./test/sourceAssertions";

const appSource = readSource(new URL("./App.tsx", import.meta.url));
const cloudAgentCatalogSource = readSource(
  new URL("./i18n/catalogs/cloudAgent.ts", import.meta.url),
);

test("cloud composer blocked reason maps a failed connection to its dedicated copy", () => {
  const source = sourceSlice(
    appSource,
    "  const selectedCloudComposerBlockedReason = useMemo(() => {",
    "  const selectedCloudConnectionStatus =",
  );
  assert.match(
    source,
    /state\.connection\.status === "failed"[\s\S]*?tCloud\("cloudThreadSendBlockedFailed"\)/,
  );
  assert.match(
    cloudAgentCatalogSource,
    /cloudThreadSendBlockedFailed:\s*\n?\s*"Could not connect to the cloud instance\. Retry the connection before sending\."/,
  );
  assert.match(
    cloudAgentCatalogSource,
    /cloudThreadSendBlockedFailed:\s*"连接云端实例失败，请重试连接后再发送。"/,
  );
});
