"use strict";

function errorMessage(error) {
  return error instanceof Error ? error.message : String(error);
}

module.exports = { errorMessage };
