"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const { openSqliteStore } = require("./storeResult.cjs");

test("openSqliteStore closes the database when a pragma or schema fails", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "store-result-"));
  const filePath = path.join(dir, "store.sqlite");
  try {
    const fake = { closed: 0, close() { this.closed += 1; } };
    class FailingDatabase {
      constructor() {
        return fake;
      }
      exec(sql) {
        if (sql.includes("BROKEN")) throw new Error("pragma failed");
      }
    }
    assert.throws(
      () => openSqliteStore(filePath, { DatabaseSync: FailingDatabase, pragmas: ["BROKEN"] }),
      /pragma failed/,
    );
    assert.equal(fake.closed, 1);

    const fakeSchema = { closed: 0, close() { this.closed += 1; } };
    class FailingSchemaDatabase {
      constructor() {
        return fakeSchema;
      }
      exec(sql) {
        if (sql.includes("CREATE TABLE")) throw new Error("schema failed");
      }
    }
    assert.throws(
      () => openSqliteStore(filePath, { DatabaseSync: FailingSchemaDatabase, schema: "CREATE TABLE t (x);" }),
      /schema failed/,
    );
    assert.equal(fakeSchema.closed, 1);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
