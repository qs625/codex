import assert from "node:assert/strict";
import type { Locator } from "playwright";

export async function selectUiOption(trigger: Locator, value: string) {
  const id = await trigger.evaluate((node) => {
    const button = node.matches(".ui-select__trigger") ? node : node.querySelector(".ui-select__trigger");
    return button?.getAttribute("id") ?? null;
  });
  assert.ok(id, "ui-select trigger must have an id");
  const triggerButton = trigger.page().locator(`#${id}`);
  if ((await triggerButton.getAttribute("aria-expanded")) !== "true") {
    await triggerButton.click();
  }
  const option = trigger.page().locator(`#${id}-listbox [role="option"][data-value="${value}"]`);
  await option.click();
}

export async function uiSelectValue(trigger: Locator) {
  return await trigger.evaluate((node) => {
    const button = node.matches(".ui-select__trigger") ? node : node.querySelector(".ui-select__trigger");
    return button?.getAttribute("data-value") ?? "";
  });
}
