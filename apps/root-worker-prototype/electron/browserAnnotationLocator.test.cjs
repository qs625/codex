"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");

const {
  MAX_BROWSER_ANNOTATION_SELECTOR_LENGTH,
  browserAnnotationSelectorHint,
} = require("./browserAnnotationLocator.cjs");

class TestElement {
  constructor(tagName, attributes = {}) {
    this.localName = tagName.toLowerCase();
    this.tagName = tagName.toUpperCase();
    this.attributes = new Map(Object.entries(attributes));
    this.children = [];
    this.parentElement = null;
    this.ownerDocument = null;
  }

  append(...children) {
    for (const child of children) {
      child.parentElement = this;
      child.ownerDocument = this.ownerDocument;
      this.children.push(child);
      assignDocument(child, this.ownerDocument);
    }
    return this;
  }

  contains(candidate) {
    for (let current = candidate; current; current = current.parentElement) {
      if (current === this) return true;
    }
    return false;
  }

  getAttribute(name) {
    return this.attributes.get(name) ?? null;
  }
}

class TestDocument {
  constructor(root) {
    this.documentElement = root;
    this.defaultView = {
      CSS: {
        escape: (value) =>
          String(value).replace(/[^a-z0-9_-]/gi, (character) => `\\${character}`),
      },
    };
    assignDocument(root, this);
  }

  querySelectorAll(selector) {
    const segments = selector.split(/\s*>\s*/);
    return allElements(this.documentElement).filter((element) => {
      let current = element;
      for (let index = segments.length - 1; index >= 0; index -= 1) {
        if (!current || !matchesSegment(current, segments[index])) {
          return false;
        }
        current = current.parentElement;
      }
      return true;
    });
  }
}

function assignDocument(element, document) {
  element.ownerDocument = document;
  for (const child of element.children) {
    child.parentElement = element;
    assignDocument(child, document);
  }
}

function allElements(root) {
  return [root, ...root.children.flatMap(allElements)];
}

function matchesSegment(element, segment) {
  if (segment.startsWith("#")) {
    return element.getAttribute("id") === unescapeIdentifier(segment.slice(1));
  }
  const tag = segment.match(/^[a-z][a-z0-9-]*/i)?.[0]?.toLowerCase() ?? "*";
  if (tag !== "*" && element.localName !== tag) {
    return false;
  }
  for (const attribute of segment.matchAll(
    /\[([a-z-]+)="((?:\\.|[^"])*)"\]/gi,
  )) {
    if (
      element.getAttribute(attribute[1]) !==
      attribute[2].replace(/\\(["\\])/g, "$1")
    ) {
      return false;
    }
  }
  const nth = Number(segment.match(/:nth-of-type\((\d+)\)/)?.[1] ?? 0);
  if (nth > 0) {
    const siblings = (element.parentElement?.children ?? []).filter(
      (candidate) => candidate.localName === element.localName,
    );
    return siblings.indexOf(element) + 1 === nth;
  }
  return true;
}

function unescapeIdentifier(value) {
  return value.replace(/\\(.)/g, "$1");
}

function locatorFor(target, root, overlayHost = null) {
  const document = new TestDocument(root);
  const selector = browserAnnotationSelectorHint(target, {
    document,
    overlayHost,
  });
  return { document, selector };
}

test("same-tag same-class sibling buttons get distinct relocatable locators", () => {
  const root = new TestElement("html");
  const body = new TestElement("body");
  const first = new TestElement("button", { class: "action" });
  const second = new TestElement("button", { class: "action" });
  root.append(body);
  body.append(first, second);

  const firstResult = locatorFor(first, root);
  const secondResult = locatorFor(second, root);
  assert.notEqual(firstResult.selector, secondResult.selector);
  assert.deepEqual(firstResult.document.querySelectorAll(firstResult.selector), [
    first,
  ]);
  assert.deepEqual(
    secondResult.document.querySelectorAll(secondResult.selector),
    [second],
  );
});

test("nested repeated components use the shortest unique ancestor path", () => {
  const root = new TestElement("html");
  const body = new TestElement("body");
  const firstCard = new TestElement("section");
  const secondCard = new TestElement("section");
  const first = new TestElement("button", { "aria-label": "Open" });
  const second = new TestElement("button", { "aria-label": "Open" });
  root.append(body);
  body.append(firstCard, secondCard);
  firstCard.append(first);
  secondCard.append(second);

  const { document, selector } = locatorFor(second, root);
  assert.match(selector, /section:nth-of-type\(2\) > /);
  assert.deepEqual(document.querySelectorAll(selector), [second]);
});

test("unique special-character ids use CSS.escape", () => {
  const root = new TestElement("html");
  const target = new TestElement("button", { id: "dialog:save/primary" });
  root.append(target);
  const { document, selector } = locatorFor(target, root);
  assert.equal(selector, "#dialog\\:save\\/primary");
  assert.deepEqual(document.querySelectorAll(selector), [target]);
});

test("id-less elements use bounded semantic attributes before nth-of-type", () => {
  const root = new TestElement("html");
  const target = new TestElement("input", {
    name: "email",
    type: "email",
  });
  const other = new TestElement("input", {
    name: "password",
    type: "password",
  });
  root.append(target, other);
  const { document, selector } = locatorFor(target, root);
  assert.match(selector, /^input\[(name|type)=/);
  assert.deepEqual(document.querySelectorAll(selector), [target]);
});

test("annotation overlay elements are excluded from uniqueness and selection", () => {
  const root = new TestElement("html");
  const pageButton = new TestElement("button");
  const overlay = new TestElement("div", {
    "data-morpheus-browser-annotation": "",
  });
  const overlayButton = new TestElement("button");
  root.append(pageButton, overlay);
  overlay.append(overlayButton);

  const { document, selector } = locatorFor(pageButton, root, overlay);
  assert.equal(selector, "button");
  assert.deepEqual(
    document
      .querySelectorAll(selector)
      .filter((candidate) => !overlay.contains(candidate)),
    [pageButton],
  );
  assert.equal(
    browserAnnotationSelectorHint(overlayButton, {
      document,
      overlayHost: overlay,
    }),
    null,
  );
});

test("locator length never exceeds the existing 300 character bound", () => {
  const root = new TestElement("html");
  const target = new TestElement("button", { id: "x".repeat(400) });
  root.append(target);
  const { document, selector } = locatorFor(target, root);
  assert.ok(selector.length <= MAX_BROWSER_ANNOTATION_SELECTOR_LENGTH);
  assert.ok(document.querySelectorAll(selector).includes(target));
});
