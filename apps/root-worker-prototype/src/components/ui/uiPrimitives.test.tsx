import assert from "node:assert/strict";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  assertIdentifiersPresent,
  compactText,
  jsxElements,
  parseSourceFile,
} from "../../test/tsxSource";
import {
  Badge,
  Button,
  Checkbox,
  Chip,
  ContextCategorySwatch,
  Disclosure,
  DisclosureChevron,
  Dot,
  Field,
  HoverRow,
  IconButton,
  Input,
  Menu,
  Radio,
  Segmented,
  Select,
  Switch,
  TabList,
  Tabs,
  TabStrip,
  Textarea,
  nextEnabledIndex,
} from "./index";

(globalThis as typeof globalThis & { React: typeof React }).React = React;

test("Button, IconButton and Chip render the expected classes and attributes", () => {
  const primary = renderToStaticMarkup(
    <Button variant="primary" leadingIcon={<span>+</span>}>
      Save
    </Button>,
  );
  assert.match(primary, /<button[^>]*type="button"/);
  assert.match(primary, /class="ui-btn ui-btn--primary"/);
  assert.match(primary, />\+<\/span>Save<\/button>/);

  const small = renderToStaticMarkup(
    <Button variant="ghost" size="sm" disabled>
      Cancel
    </Button>,
  );
  assert.match(small, /class="ui-btn ui-btn--ghost ui-btn--sm"/);
  assert.match(small, /disabled=""/);

  const icon = renderToStaticMarkup(
    <IconButton label="Refresh" active size="sm">
      <svg />
    </IconButton>,
  );
  assert.match(icon, /class="ui-icon-btn ui-icon-btn--on ui-icon-btn--sm"/);
  assert.match(icon, /aria-label="Refresh"/);
  assert.match(icon, /aria-pressed="true"/);

  const chip = renderToStaticMarkup(
    <Chip onClick={() => {}} disabled ariaLabel="Remove token">
      49.5M tokens
    </Chip>,
  );
  assert.match(chip, /<button[^>]*class="ui-chip ui-chip--button"/);
  assert.match(chip, /aria-label="Remove token"/);
  assert.match(chip, /disabled=""/);

  const staticChip = renderToStaticMarkup(<Chip>Plain chip</Chip>);
  assert.match(staticChip, /<span class="ui-chip">Plain chip<\/span>/);
});

test("Disclosure renders shared chevron state, labels and title fallback", () => {
  const collapsed = renderToStaticMarkup(
    <Disclosure label="Show details" isOpen={false} size="sm" aria-controls="panel">
      <span>Details</span>
    </Disclosure>,
  );
  assert.match(collapsed, /<button[^>]*type="button"/);
  assert.match(collapsed, /class="ui-disclosure ui-disclosure--sm"/);
  assert.match(collapsed, /aria-label="Show details"/);
  assert.match(collapsed, /title="Show details"/);
  assert.match(collapsed, /aria-expanded="false"/);
  assert.match(collapsed, /aria-controls="panel"/);
  assert.match(collapsed, /class="ui-disclosure__chevron" data-disclosure-state="collapsed" aria-hidden="true"/);
  assert.match(collapsed, /<svg viewBox="0 0 24 24" aria-hidden="true">/);
  assert.match(collapsed, />Details<\/span>/);

  const expanded = renderToStaticMarkup(
    <Disclosure label="Hide details" isOpen title="Hide details" />,
  );
  assert.match(expanded, /class="ui-disclosure is-open"/);
  assert.match(expanded, /aria-expanded="true"/);
  assert.match(expanded, /title="Hide details"/);
  assert.match(expanded, /class="ui-disclosure__chevron is-open" data-disclosure-state="expanded"/);

  const chevron = renderToStaticMarkup(
    <DisclosureChevron isOpen={false} className="tree-toggle" />,
  );
  assert.match(chevron, /class="ui-disclosure__chevron tree-toggle" data-disclosure-state="collapsed"/);
});

test("Select renders a labelled trigger and closed state without a listbox", () => {
  const markup = renderToStaticMarkup(
    <Select
      id="provider"
      ariaLabel="Provider"
      value="openai"
      options={[
        { value: "openai", label: "OpenAI" },
        { value: "acme", label: "Acme", disabled: true },
      ]}
      onChange={() => {}}
    />,
  );
  assert.match(markup, /<button[^>]*id="provider"/);
  assert.match(markup, /aria-haspopup="listbox"/);
  assert.match(markup, /aria-expanded="false"/);
  assert.match(markup, /aria-label="Provider"/);
  assert.match(markup, /class="ui-select__value">OpenAI<\/span>/);
  assert.doesNotMatch(markup, /role="listbox"/);

  const disabled = renderToStaticMarkup(
    <Select
      ariaLabel="Provider"
      value={null}
      placeholder="Choose one"
      disabled
      options={[{ value: "openai", label: "OpenAI" }]}
      onChange={() => {}}
    />,
  );
  assert.match(disabled, /disabled=""/);
  assert.match(disabled, /class="ui-select__value">Choose one<\/span>/);
});

test("Switch, Checkbox and Radio preserve native semantics", () => {
  const on = renderToStaticMarkup(
    <Switch checked label="Auto compact" onCheckedChange={() => {}} />,
  );
  assert.match(on, /<button[^>]*role="switch"/);
  assert.match(on, /aria-checked="true"/);
  assert.match(on, /aria-label="Auto compact"/);
  assert.match(on, /class="ui-switch__track" aria-hidden="true"/);
  assert.match(on, /class="ui-switch__thumb"/);

  const off = renderToStaticMarkup(
    <Switch checked={false} aria-label="Auto compact" />,
  );
  assert.match(off, /aria-checked="false"/);

  const checkbox = renderToStaticMarkup(
    <Checkbox name="enabled" defaultChecked label="Enable" />,
  );
  assert.match(checkbox, /<label class="ui-check">/);
  assert.match(checkbox, /<input[^>]*type="checkbox"/);
  assert.match(checkbox, /<span class="ui-check__box" aria-hidden="true">✓<\/span>/);
  assert.match(checkbox, />Enable<\/label>/);

  const radio = renderToStaticMarkup(
    <Radio name="mode" value="fast" defaultChecked label="Fast" />,
  );
  assert.match(radio, /<input[^>]*type="radio"/);
  assert.match(radio, /<span class="ui-check__radio" aria-hidden="true"><\/span>/);
  assert.match(radio, />Fast<\/label>/);
});

test("Segmented exposes tablist semantics, counts and disabled tabs", () => {
  const markup = renderToStaticMarkup(
    <Segmented
      ariaLabel="Task state"
      value="doing"
      options={[
        { value: "todo", label: "Todo", count: 2 },
        { value: "doing", label: "Doing", count: 9, controls: "panel-doing" },
        { value: "done", label: "Done", disabled: true },
      ]}
      onChange={() => {}}
    />,
  );
  assert.match(markup, /role="tablist"/);
  assert.match(markup, /aria-label="Task state"/);
  assert.match(markup, /role="tab"[^>]*aria-selected="true"[^>]*aria-controls="panel-doing"/);
  assert.match(markup, /class="ui-segmented__count">9<\/span>/);
  assert.equal((markup.match(/tabindex="0"/g) ?? []).length, 1);
  assert.match(markup, /role="tab"[^>]*disabled=""/);
  assert.equal(nextEnabledIndex([
    { value: "a", label: "A" },
    { value: "b", label: "B", disabled: true },
    { value: "c", label: "C" },
  ], 0, 1), 2);
});

test("Tabs and TabStrip render roving tabindex, status dots, close actions and add button", () => {
  const tabs = renderToStaticMarkup(
    <TabList
      ariaLabel="Workspace tabs"
      activeId="self"
      idPrefix="workspace"
      tabs={[
        { id: "self", label: "/self", status: "run", closable: true, controls: "panel-self" },
        { id: "config", label: "Config", disabled: true },
      ]}
      onSelect={() => {}}
      onClose={() => {}}
    />,
  );
  assert.match(tabs, /role="tablist"/);
  assert.match(tabs, /aria-label="Workspace tabs"/);
  assert.match(tabs, /id="workspace-tab-self"/);
  assert.match(tabs, /aria-selected="true"/);
  assert.match(tabs, /aria-controls="panel-self"/);
  assert.match(tabs, /class="ui-tab__dot ui-tab__dot--run" aria-hidden="true"/);
  assert.match(tabs, /class="ui-tab__close" aria-label="关闭 \/self"/);
  assert.match(tabs, /aria-disabled="true"/);
  assert.equal((tabs.match(/role="tab"[^>]*tabindex="0"/g) ?? []).length, 1);
  assert.match(tabs, /role="tab"[^>]*aria-disabled="true"[^>]*tabindex="-1"/);
  assert.match(tabs, /class="ui-tab__close"[^>]*tabindex="0"/);

  const strip = renderToStaticMarkup(
    <TabStrip
      ariaLabel="Workspace tabs"
      activeId="self"
      tabs={[{ id: "self", label: "/self" }]}
      onSelect={() => {}}
      onAdd={() => {}}
      addLabel="Add workspace tab"
    />,
  );
  assert.match(strip, /class="ui-tabstrip"/);
  assert.match(strip, /class="ui-tabstrip__list"/);
  assert.match(strip, /class="ui-icon-btn ui-tabstrip__add"/);
  assert.match(strip, /aria-label="Add workspace tab"/);
  assert.ok(strip.indexOf("ui-tabstrip__add") > strip.indexOf("ui-tabs"), "add button follows the tab list");

  const wrapped = renderToStaticMarkup(
    <Tabs
      activeId="self"
      tabs={[{ id: "self", label: "/self" }]}
      onSelect={() => {}}
      listProps={{ title: "Tabs list" }}
    />,
  );
  assert.match(wrapped, /title="Tabs list"/);
});

test("Menu renders menu semantics, separators, shortcuts and danger state", () => {
  const markup = renderToStaticMarkup(
    <Menu
      ariaLabel="Thread actions"
      items={[
        { id: "copy", label: "Copy", shortcut: "⌘C" },
        { id: "delete", label: "Delete", danger: true, separatorBefore: true },
        { id: "archive", label: "Archive", disabled: true },
      ]}
    />,
  );
  assert.match(markup, /role="menu"/);
  assert.match(markup, /aria-label="Thread actions"/);
  assert.match(markup, /role="separator"/);
  assert.match(markup, /class="ui-menu__item ui-menu__item--danger"/);
  assert.match(markup, /class="ui-menu__shortcut">⌘C<\/span>/);
  assert.match(markup, /role="menuitem"[^>]*aria-disabled="true"/);
});

test("Input, Textarea and Field connect labels, hints, errors and invalid state", () => {
  const field = renderToStaticMarkup(
    <Field
      label="Model"
      htmlFor="model"
      hint="Used for new threads"
      error="Model is required"
      hintId="model-hint"
      errorId="model-error"
      source="config.toml"
    >
      <Input id="model" aria-describedby="existing" />
    </Field>,
  );
  assert.match(field, /class="ui-field ui-field--with-source"/);
  assert.match(field, /<label class="ui-field__label" for="model">Model<\/label>/);
  assert.match(field, /<input[^>]*id="model"/);
  assert.match(field, /aria-describedby="existing model-hint model-error"/);
  assert.match(field, /aria-invalid="true"/);
  assert.match(field, /id="model-hint">Used for new threads<\/div>/);
  assert.match(field, /id="model-error" role="alert">Model is required<\/div>/);
  assert.match(field, /class="ui-field__source">config\.toml<\/div>/);

  const textarea = renderToStaticMarkup(
    <Textarea aria-label="Instructions" rows={4} />,
  );
  assert.match(textarea, /class="ui-textarea"/);
  assert.match(textarea, /rows="4"/);
});

test("Badge, Chip and Dot render all P1 visual variants and accessible labels", () => {
  assert.match(renderToStaticMarkup(<Badge>Default</Badge>), /class="ui-badge"/);
  for (const variant of ["accent", "ok", "warn", "danger"] as const) {
    assert.match(
      renderToStaticMarkup(<Badge variant={variant}>{variant}</Badge>),
      new RegExp(`class="ui-badge ui-badge--${variant}"`),
    );
  }
  for (const variant of ["run", "warn", "danger", "accent", "idle"] as const) {
    const decorative = renderToStaticMarkup(<Dot variant={variant} />);
    assert.match(decorative, new RegExp(`class="ui-dot ui-dot--${variant}"`));
    assert.match(decorative, /aria-hidden="true"/);
  }
  const status = renderToStaticMarkup(
    <Dot variant="warn" decorative={false} label="Needs approval" />,
  );
  assert.match(status, /role="img"/);
  assert.match(status, /aria-label="Needs approval"/);
  assert.doesNotMatch(status, /aria-hidden/);
});

test("ContextCategorySwatch renders a shared square swatch with color and size variants", () => {
  const md = renderToStaticMarkup(
    <ContextCategorySwatch color="var(--ctx-compact)" />,
  );
  assert.match(md, /class="ui-context-swatch"/);
  assert.match(md, /style="background:var\(--ctx-compact\)"/);
  assert.match(md, /aria-hidden="true"/);

  const sm = renderToStaticMarkup(
    <ContextCategorySwatch
      color="var(--ctx-file-reads)"
      size="sm"
      className="legend-swatch"
    />,
  );
  assert.match(sm, /class="ui-context-swatch ui-context-swatch--sm legend-swatch"/);
  assert.match(sm, /style="background:var\(--ctx-file-reads\)"/);
});

test("HoverRow renders selected/current semantics, depth and actions", () => {
  const markup = renderToStaticMarkup(
    <HoverRow
      current
      selected
      depth={2}
      leading={<span className="lead" />}
      actions={<button aria-label="Delete row">×</button>}
    >
      self
    </HoverRow>,
  );
  assert.match(markup, /role="button"/);
  assert.match(markup, /class="ui-row"/);
  assert.match(markup, /data-depth="2"/);
  assert.match(markup, /--ui-row-depth:2/);
  assert.match(markup, /aria-current="true"/);
  assert.match(markup, /aria-selected="true"/);
  assert.match(markup, /tabindex="0"/);
  assert.match(markup, /class="ui-row__name">self<\/span>/);
  assert.match(markup, /class="ui-row__actions"/);
  assert.match(markup, /aria-label="Delete row"/);

  const disabled = renderToStaticMarkup(
    <HoverRow disabled role="treeitem">
      disabled
    </HoverRow>,
  );
  assert.match(disabled, /role="treeitem"/);
  assert.match(disabled, /aria-disabled="true"/);
  assert.match(disabled, /tabindex="-1"/);
});

test("interactive primitives keep the keyboard, focus and outside-click contracts", () => {
  const select = compactText(parseSourceFile(new URL("./Select.tsx", import.meta.url)));
  for (const contract of [
    'event.key==="Enter"',
    'event.key===""',
    'event.key==="ArrowDown"',
    'event.key==="ArrowUp"',
    'event.key==="Escape"',
    'event.key==="Tab"',
    'event.key==="Home"',
    'event.key==="End"',
    "aria-activedescendant={activeId}",
    'role="listbox"',
    'role="option"',
    "aria-selected={isSelected}",
    "aria-disabled={option.disabled?true:undefined}",
    'data-active={index===activeIndex?"true":undefined}',
    'document.addEventListener("pointerdown",handlePointerDown)',
    'triggerRef.current?.focus()',
    'setFlipUp(spaceBelow<menuRect.height+12&&spaceAbove>spaceBelow)',
    'setAlignRight(triggerRect.left+menuRect.width>window.innerWidth-8&&triggerRect.right>menuRect.width,)',
  ]) {
    assert.ok(select.includes(contract), `Select contract missing: ${contract}`);
  }

  const menu = compactText(parseSourceFile(new URL("./Menu.tsx", import.meta.url)));
  for (const contract of [
    'event.key==="Escape"',
    'event.key==="ArrowDown"',
    'event.key==="ArrowUp"',
    'event.key==="Home"',
    'event.key==="End"',
    'event.key==="Enter"',
    'event.key===""',
    "queueMicrotask(()=>itemRefs.current[initial]?.focus())",
    "restoreFocus()",
    'role="menu"',
    'role="menuitem"',
    'role="separator"',
    'aria-disabled={item.disabled?true:undefined}',
    'data-active={active?"true":undefined}',
  ]) {
    assert.ok(menu.includes(contract), `Menu contract missing: ${contract}`);
  }

  const tabs = compactText(parseSourceFile(new URL("./Tabs.tsx", import.meta.url)));
  for (const contract of [
    'orientation==="vertical"?"ArrowUp":"ArrowLeft"',
    'orientation==="vertical"?"ArrowDown":"ArrowRight"',
    "focusTab(nextIndex)",
    'role="tablist"',
    'role="tab"',
    "aria-selected={selected}",
    "aria-disabled={tab.disabled?true:undefined}",
    'event.target!==event.currentTarget',
    'event.stopPropagation()',
  ]) {
    assert.ok(tabs.includes(contract), `Tabs contract missing: ${contract}`);
  }

  const segmented = compactText(parseSourceFile(new URL("./Segmented.tsx", import.meta.url)));
  for (const contract of [
    'event.key!=="ArrowLeft"&&event.key!=="ArrowRight"',
    "nextEnabledIndex(options,selectedIndex,direction)",
    'buttons[nextIndex]?.focus()',
    'role="tablist"',
    'role="tab"',
    "aria-selected={selected}",
    "tabIndex={option.disabled?-1:selected?0:-1}",
  ]) {
    assert.ok(segmented.includes(contract), `Segmented contract missing: ${contract}`);
  }

  const hoverRow = compactText(parseSourceFile(new URL("./HoverRow.tsx", import.meta.url)));
  for (const contract of [
    'event.key==="Enter"||event.key===""',
    "event.target!==event.currentTarget",
    "event.stopPropagation()",
    "aria-current={current?\"true\":undefined}",
    "aria-selected={selected!==undefined?selected:undefined}",
    "aria-disabled={disabled?true:undefined}",
  ]) {
    assert.ok(hoverRow.includes(contract), `HoverRow contract missing: ${contract}`);
  }

  const fieldSource = parseSourceFile(new URL("./Field.tsx", import.meta.url));
  assertIdentifiersPresent(fieldSource, ["cloneElement", "mergeDescribedBy"]);
  assert.ok(compactText(fieldSource).includes('"aria-describedby"'));
  assert.ok(compactText(fieldSource).includes('"aria-invalid"'));
  assert.equal(jsxElements(fieldSource, "label").length, 1);
});
