// Compatibility re-export: the implementation lives in `electron/cloud/provider.cjs`
// (T69-32 step 3). Kept so existing callers and tests keep their require path.

"use strict";

const provider = require("./cloud/provider.cjs");

module.exports = {
  DEFAULT_CONTROL_URL: provider.DEFAULT_CONTROL_URL,
  createCloudAgentApi: provider.createCloudAgentApi,
  resolveControlConfig: provider.resolveControlConfig,
};
