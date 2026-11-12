import assert from "node:assert/strict";
import test from "node:test";

import {
  DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
  TERMINAL_FONT_FAMILIES,
  currentTerminalDisplayPreferences,
  subscribeTerminalDisplayPreferences,
  readTerminalDisplayPreferences,
  resetTerminalDisplayPreferences,
  storeTerminalDisplayPreferences,
  terminalFontFamilyValue,
  updateTerminalDisplayPreferences,
} from "./terminalDisplayPreferences";

function makeStorage(initialValue: string | null = null) {
  let value = initialValue;
  return {
    getItem(_key: string) {
      return value;
    },
    setItem(_key: string, next: string) {
      value = next;
    },
    removeItem(_key: string) {
      value = null;
    },
  };
}

test("same-renderer listeners receive preferences even when storage fails", () => {
  const values: number[] = [];
  const unsubscribe = subscribeTerminalDisplayPreferences((value) => values.push(value.fontSize));
  const unavailable = {
    getItem: () => null,
    setItem: () => { throw new Error("blocked"); },
    removeItem: () => { throw new Error("blocked"); },
  };
  storeTerminalDisplayPreferences({ fontFamily: "nerd", fontSize: 17, lineHeight: 1.2 }, unavailable);
  assert.equal(currentTerminalDisplayPreferences().fontSize, 17);
  assert.deepEqual(values, [17]);
  unsubscribe();
  resetTerminalDisplayPreferences(unavailable);
  assert.deepEqual(currentTerminalDisplayPreferences(), DEFAULT_TERMINAL_DISPLAY_PREFERENCES);
  assert.deepEqual(values, [17]);
});

test("terminal display preferences fall back for missing, malformed, and invalid storage", () => {
  assert.deepEqual(
    readTerminalDisplayPreferences(makeStorage()),
    DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
  );
  assert.deepEqual(
    readTerminalDisplayPreferences(makeStorage("{")),
    DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
  );
  assert.deepEqual(
    readTerminalDisplayPreferences(
      makeStorage(
        JSON.stringify({
          fontFamily: "unknown",
          fontSize: 100,
          lineHeight: 0,
        }),
      ),
    ),
    {
      fontFamily: DEFAULT_TERMINAL_DISPLAY_PREFERENCES.fontFamily,
      fontSize: 12,
      lineHeight: 1.18,
    },
  );
});

test("terminal display preferences default to a Nerd Font-friendly stack", () => {
  const defaultStack = terminalFontFamilyValue(
    DEFAULT_TERMINAL_DISPLAY_PREFERENCES.fontFamily,
  );
  const optionLabels = TERMINAL_FONT_FAMILIES.map((option) => option.label);

  assert.equal(DEFAULT_TERMINAL_DISPLAY_PREFERENCES.fontFamily, "nerd");
  assert.ok(optionLabels.includes("Nerd Font"));
  assert.match(defaultStack, /"CaskaydiaCove Nerd Font Mono"/);
  assert.match(defaultStack, /"Cascadia Code NF"/);
  assert.match(defaultStack, /"Symbols Nerd Font"/);
  assert.match(defaultStack, /"Cascadia Code"/);
  assert.match(defaultStack, /monospace/);
});

test("terminal display preferences keep legacy font ids valid", () => {
  for (const fontFamily of ["system", "cascadia", "jetbrains"] as const) {
    assert.equal(
      readTerminalDisplayPreferences(
        makeStorage(
          JSON.stringify({
            fontFamily,
            fontSize: 12,
            lineHeight: 1.18,
          }),
        ),
      ).fontFamily,
      fontFamily,
    );
  }
});

test("legacy terminal font options also prefer Nerd Font fallbacks", () => {
  assert.match(
    terminalFontFamilyValue("system"),
    /"CaskaydiaCove Nerd Font Mono".*monospace/,
  );
  assert.match(
    terminalFontFamilyValue("cascadia"),
    /"Cascadia Code NF".*"Cascadia Code".*monospace/,
  );
  assert.match(
    terminalFontFamilyValue("jetbrains"),
    /"JetBrainsMono Nerd Font Mono".*"JetBrains Mono".*monospace/,
  );
});

test("terminal display preferences restore valid persisted values", () => {
  const storage = makeStorage();
  storeTerminalDisplayPreferences(
    {
      fontFamily: "jetbrains",
      fontSize: 15,
      lineHeight: 1.35,
    },
    storage,
  );

  assert.deepEqual(readTerminalDisplayPreferences(storage), {
    fontFamily: "jetbrains",
    fontSize: 15,
    lineHeight: 1.35,
  });
});

test("terminal display preferences keep persisted restore strict for numeric ranges", () => {
  assert.deepEqual(
    readTerminalDisplayPreferences(
      makeStorage(
        JSON.stringify({
          fontFamily: "cascadia",
          fontSize: 9,
          lineHeight: 2.01,
        }),
      ),
    ),
    {
      fontFamily: "cascadia",
      fontSize: DEFAULT_TERMINAL_DISPLAY_PREFERENCES.fontSize,
      lineHeight: DEFAULT_TERMINAL_DISPLAY_PREFERENCES.lineHeight,
    },
  );
});

test("terminal display preferences clamp and step interactive updates", () => {
  const updated = updateTerminalDisplayPreferences(
    DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
    {
      fontSize: 100,
      lineHeight: 1.234,
    },
  );

  assert.deepEqual(updated, {
    ...DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
    fontSize: 22,
    lineHeight: 1.25,
  });
});

test("terminal display preferences normalize updates and reset to defaults", () => {
  const storage = makeStorage();
  const updated = updateTerminalDisplayPreferences(
    DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
    {
      fontFamily: "cascadia",
      fontSize: 13,
      lineHeight: 1.25,
    },
  );
  storeTerminalDisplayPreferences(updated, storage);

  assert.deepEqual(
    resetTerminalDisplayPreferences(storage),
    DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
  );
  assert.deepEqual(
    readTerminalDisplayPreferences(storage),
    DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
  );
});

test("line-height steps display and persist without floating-point tails", () => {
  const storage = makeStorage();
  for (let hundredths = 100; hundredths <= 200; hundredths += 5) {
    const expected = hundredths / 100;
    const updated = updateTerminalDisplayPreferences(
      DEFAULT_TERMINAL_DISPLAY_PREFERENCES,
      { lineHeight: expected },
    );
    assert.equal(updated.lineHeight, expected);
    assert.equal(String(updated.lineHeight), String(expected));
    storeTerminalDisplayPreferences(updated, storage);
    assert.equal(readTerminalDisplayPreferences(storage).lineHeight, expected);
  }
  assert.equal(readTerminalDisplayPreferences(makeStorage(
    JSON.stringify({ lineHeight: 1.18 }),
  )).lineHeight, 1.18);
  assert.equal(updateTerminalDisplayPreferences(
    DEFAULT_TERMINAL_DISPLAY_PREFERENCES, { lineHeight: NaN },
  ).lineHeight, 1.18);
  resetTerminalDisplayPreferences(storage);
});
