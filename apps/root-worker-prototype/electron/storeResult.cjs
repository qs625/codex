"use strict";

const path = require("node:path");

function storeError(code, message) {
  return { ok: false, error: { code, message } };
}

function defaultGenerateId() {
  return require("node:crypto").randomUUID();
}

function openSqliteStore(filePath, { DatabaseSync, pragmas = [], schema = "" } = {}) {
  if (filePath !== ":memory:") {
    require("node:fs").mkdirSync(path.dirname(filePath), { recursive: true });
  }
  const Database = DatabaseSync ?? require("node:sqlite").DatabaseSync;
  const db = new Database(filePath);
  try {
    db.exec("PRAGMA journal_mode = WAL;");
    for (const pragma of pragmas) {
      db.exec(pragma);
    }
    if (schema) {
      db.exec(schema);
    }
  } catch (error) {
    closeSqliteQuietly(db);
    throw error;
  }
  return db;
}

function closeSqliteQuietly(db) {
  try {
    db.close();
  } catch {
    // Closing twice, or after an aborted init, must not throw at shutdown.
  }
}

module.exports = {
  closeSqliteQuietly,
  defaultGenerateId,
  openSqliteStore,
  storeError,
};
