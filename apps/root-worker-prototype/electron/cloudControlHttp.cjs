// Compatibility re-export: the implementation lives in `electron/cloud/provider.cjs`
// (T69-32 step 3). Kept so existing callers and tests keep their require path.

"use strict";

const provider = require("./cloud/provider.cjs");

module.exports = {
  CONTROL_URL_ERROR_MESSAGE: provider.CONTROL_URL_ERROR_MESSAGE,
  DEFAULT_TIMEOUT_MS: provider.DEFAULT_TIMEOUT_MS,
  controlWebBase: provider.controlWebBase,
  redactUrls: provider.redactUrls,
  resolveControlWebBase: provider.resolveControlWebBase,
  requestControlJson: provider.requestControlJson,
  validateControlUrl: provider.validateControlUrl,
};

module.exports.__test = {
  SESSION_COOKIE_NAME: provider.__test.SESSION_COOKIE_NAME,
};
