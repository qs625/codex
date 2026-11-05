"use strict";

const MAX_BROWSER_ANNOTATION_SELECTOR_LENGTH = 300;
const MAX_SEMANTIC_ATTRIBUTE_LENGTH = 80;
const SEMANTIC_ATTRIBUTES = ["aria-label", "name", "type"];

function browserAnnotationSelectorHint(element, options = {}) {
  const document = options.document ?? element?.ownerDocument;
  const overlayHost = options.overlayHost ?? null;
  if (!element || !document?.querySelectorAll || overlayHost?.contains(element)) {
    return null;
  }

  const uniqueIdSelector = idSelector(element, document);
  if (
    uniqueIdSelector &&
    selectorMatchesOnlyTarget(
      document,
      uniqueIdSelector,
      element,
      overlayHost,
    )
  ) {
    return uniqueIdSelector;
  }

  let paths = segmentCandidates(element, document);
  let fallback = shortestMatchingSelector(
    document,
    paths,
    element,
    overlayHost,
  );
  const directUnique = shortestUniqueSelector(
    document,
    paths,
    element,
    overlayHost,
  );
  if (directUnique) {
    return directUnique;
  }

  let ancestor = element.parentElement;
  while (ancestor && ancestor !== document) {
    const ancestorSegments = segmentCandidates(ancestor, document);
    const nextPaths = [];
    for (const ancestorSegment of ancestorSegments) {
      for (const path of paths) {
        const candidate = `${ancestorSegment} > ${path}`;
        if (candidate.length <= MAX_BROWSER_ANNOTATION_SELECTOR_LENGTH) {
          nextPaths.push(candidate);
        }
      }
    }
    paths = [...new Set(nextPaths)]
      .sort((left, right) => left.length - right.length)
      .slice(0, 24);
    if (paths.length === 0) {
      break;
    }
    fallback ??= shortestMatchingSelector(
      document,
      paths,
      element,
      overlayHost,
    );
    const unique = shortestUniqueSelector(
      document,
      paths,
      element,
      overlayHost,
    );
    if (unique) {
      return unique;
    }
    ancestor = ancestor.parentElement;
  }

  return fallback ?? safeTagName(element);
}

function segmentCandidates(element, document) {
  const tag = safeTagName(element);
  const candidates = [];
  const elementId = idSelector(element, document);
  if (elementId) {
    candidates.push(elementId);
  }

  const semantic = SEMANTIC_ATTRIBUTES.flatMap((name) => {
    const value = boundedSemanticAttribute(element.getAttribute?.(name));
    return value === null
      ? []
      : [`${tag}[${name}=${escapeCssString(value)}]`];
  });
  candidates.push(...semantic);

  const name = boundedSemanticAttribute(element.getAttribute?.("name"));
  const type = boundedSemanticAttribute(element.getAttribute?.("type"));
  if (name !== null && type !== null) {
    candidates.push(
      `${tag}[name=${escapeCssString(name)}][type=${escapeCssString(type)}]`,
    );
  }
  candidates.push(tag);

  const nth = nthOfType(element);
  if (nth > 0) {
    candidates.push(`${tag}:nth-of-type(${nth})`);
  }
  return [...new Set(candidates)]
    .filter(
      (candidate) =>
        candidate.length > 0 &&
        candidate.length <= MAX_BROWSER_ANNOTATION_SELECTOR_LENGTH,
    )
    .sort((left, right) => left.length - right.length);
}

function idSelector(element, document) {
  const id = element.getAttribute?.("id");
  if (!id) {
    return null;
  }
  const escaped = cssEscapeIdentifier(
    id,
    document?.defaultView?.CSS?.escape,
  );
  const selector = `#${escaped}`;
  return selector.length <= MAX_BROWSER_ANNOTATION_SELECTOR_LENGTH
    ? selector
    : null;
}

function shortestUniqueSelector(document, selectors, target, overlayHost) {
  return selectors.find((selector) =>
    selectorMatchesOnlyTarget(document, selector, target, overlayHost),
  );
}

function shortestMatchingSelector(document, selectors, target, overlayHost) {
  return selectors.find((selector) =>
    querySelectorAll(document, selector, overlayHost).includes(target),
  );
}

function selectorMatchesOnlyTarget(document, selector, target, overlayHost) {
  const matches = querySelectorAll(document, selector, overlayHost);
  return matches.length === 1 && matches[0] === target;
}

function querySelectorAll(document, selector, overlayHost) {
  try {
    return [...document.querySelectorAll(selector)].filter(
      (candidate) => !overlayHost?.contains(candidate),
    );
  } catch {
    return [];
  }
}

function safeTagName(element) {
  const tag = String(element.localName || element.tagName || "").toLowerCase();
  return /^[a-z][a-z0-9-]*$/.test(tag) ? tag : "*";
}

function nthOfType(element) {
  const parent = element.parentElement;
  if (!parent?.children) {
    return 1;
  }
  const tag = safeTagName(element);
  let ordinal = 0;
  for (const sibling of parent.children) {
    if (safeTagName(sibling) === tag) {
      ordinal += 1;
    }
    if (sibling === element) {
      return ordinal;
    }
  }
  return 0;
}

function boundedSemanticAttribute(value) {
  if (typeof value !== "string") {
    return null;
  }
  const normalized = value.trim();
  if (
    !normalized ||
    normalized.length > MAX_SEMANTIC_ATTRIBUTE_LENGTH ||
    /[\u0000-\u001f\u007f]/.test(normalized)
  ) {
    return null;
  }
  return normalized;
}

function escapeCssString(value) {
  return `"${Array.from(value, (character) => {
    const codePoint = character.codePointAt(0) ?? 0;
    if (character === `"` || character === "\\") {
      return `\\${character}`;
    }
    if (codePoint < 0x20 || codePoint === 0x7f) {
      return `\\${codePoint.toString(16)} `;
    }
    return character;
  }).join("")}"`;
}

function cssEscapeIdentifier(value, nativeEscape) {
  if (typeof nativeEscape === "function") {
    return nativeEscape(value);
  }
  return Array.from(String(value), (character, index) => {
    const codePoint = character.codePointAt(0) ?? 0;
    if (codePoint === 0) {
      return "\uFFFD";
    }
    if (
      (codePoint >= 0x1 && codePoint <= 0x1f) ||
      codePoint === 0x7f ||
      (index === 0 && codePoint >= 0x30 && codePoint <= 0x39) ||
      (index === 1 &&
        codePoint >= 0x30 &&
        codePoint <= 0x39 &&
        value[0] === "-")
    ) {
      return `\\${codePoint.toString(16)} `;
    }
    if (
      codePoint >= 0x80 ||
      character === "-" ||
      character === "_" ||
      /[a-z0-9]/i.test(character)
    ) {
      return character;
    }
    return `\\${character}`;
  }).join("");
}

module.exports = {
  MAX_BROWSER_ANNOTATION_SELECTOR_LENGTH,
  browserAnnotationSelectorHint,
};
