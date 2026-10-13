import type { ConversationCell, ConversationEntry } from "../types";

export type ConversationSearchResult = {
  id: string;
  cellId: string;
  entryId: string;
  source: string;
  sourceLabel: string;
  matchIndex: number;
  start: number;
  end: number;
  preview: string;
};

export type ConversationSearchQueryIssue = {
  type: "too_long";
  maxChars: number;
};

export type ConversationSearchResponse = {
  results: ConversationSearchResult[];
  limited: boolean;
  queryIssue: ConversationSearchQueryIssue | null;
};

type SearchTextSource = {
  key: string;
  label: string;
  text: string;
};

type SearchTextMatch = {
  start: number;
  end: number;
};

type ObserveSearchWindow = (value: string) => void;

type ConversationSearchAsyncOptions = {
  signal?: AbortSignal;
  yieldControl?: () => Promise<void>;
};

export const MAX_SEARCH_QUERY_CHARS = 1_024;
export const SEARCH_TEXT_CHUNK_CHARS = 16_384;
const MAX_SEARCH_RESULTS = 2_000;
const SEARCH_CHUNKS_PER_YIELD = 8;
const CASED_CHARACTER = /^\p{Cased}$/u;
const CASE_IGNORABLE_CHARACTER = /^\p{Case_Ignorable}$/u;
const MARK_CHARACTER = /^\p{Mark}$/u;
const TURKIC_BEFORE_DOT_CACHE = new Map<string, boolean>();
const LITHUANIAN_MORE_ABOVE_CACHE = new Map<string, boolean>();

export function buildConversationSearchResults(
  cells: ConversationCell[],
  query: string,
): ConversationSearchResponse {
  const scan = scanConversationSearchResults(cells, query);
  let step = scan.next();
  while (!step.done) {
    step = scan.next();
  }
  return step.value;
}

export async function buildConversationSearchResultsAsync(
  cells: ConversationCell[],
  query: string,
  options: ConversationSearchAsyncOptions = {},
): Promise<ConversationSearchResponse> {
  const scan = scanConversationSearchResults(cells, query);
  const yieldControl =
    options.yieldControl ??
    (() => new Promise<void>((resolve) => globalThis.setTimeout(resolve, 0)));
  let chunksSinceYield = 0;

  while (true) {
    throwIfSearchAborted(options.signal);
    const step = scan.next();
    if (step.done) {
      return step.value;
    }
    chunksSinceYield += 1;
    if (chunksSinceYield >= SEARCH_CHUNKS_PER_YIELD) {
      chunksSinceYield = 0;
      await yieldControl();
    }
  }
}

export function emptyConversationSearchResponse(
  query: string,
): ConversationSearchResponse {
  return {
    results: [],
    limited: false,
    queryIssue:
      query.length > MAX_SEARCH_QUERY_CHARS
        ? {
            type: "too_long",
            maxChars: MAX_SEARCH_QUERY_CHARS,
          }
        : null,
  };
}

function* scanConversationSearchResults(
  cells: ConversationCell[],
  query: string,
): Generator<void, ConversationSearchResponse> {
  const initialResponse = emptyConversationSearchResponse(query);
  if (initialResponse.queryIssue) {
    return initialResponse;
  }
  const locale = resolvedSearchLocale();
  const normalizedQuery = query.trim().toLocaleLowerCase(locale);
  if (!normalizedQuery) {
    return initialResponse;
  }
  const results: ConversationSearchResult[] = [];

  for (const cell of cells) {
    for (const entry of cell.entries) {
      for (const source of collectEntrySearchSources(entry)) {
        const matches = findCaseInsensitiveTextMatchChunks(
          source.text,
          normalizedQuery,
          undefined,
          locale,
        );
        for (const chunkMatches of matches) {
          for (const match of chunkMatches) {
            if (results.length >= MAX_SEARCH_RESULTS) {
              return { results, limited: true, queryIssue: null };
            }
            results.push({
              id: `${cell.id}:${entry.id}:${source.key}:${match.start}`,
              cellId: cell.id,
              entryId: entry.id,
              source: source.key,
              sourceLabel: source.label,
              matchIndex: match.start,
              start: match.start,
              end: match.end,
              preview: buildSearchPreview(source.text, match.start, match.end),
            });
          }
          yield;
        }
      }
    }
  }

  return { results, limited: false, queryIssue: null };
}

export function* findCaseInsensitiveTextMatches(
  text: string,
  normalizedQuery: string,
  observeWindow?: ObserveSearchWindow,
  locale = resolvedSearchLocale(),
): Generator<SearchTextMatch> {
  for (const matches of findCaseInsensitiveTextMatchChunks(
    text,
    normalizedQuery,
    observeWindow,
    locale,
  )) {
    yield* matches;
  }
}

function* findCaseInsensitiveTextMatchChunks(
  text: string,
  normalizedQuery: string,
  observeWindow?: ObserveSearchWindow,
  locale = resolvedSearchLocale(),
): Generator<SearchTextMatch[]> {
  if (!text || !normalizedQuery) {
    return;
  }

  const overlapChars = normalizedQuery.length + 2;
  let chunkStart = 0;
  let nextAllowedStart = 0;

  while (chunkStart < text.length) {
    let chunkEnd = Math.min(text.length, chunkStart + SEARCH_TEXT_CHUNK_CHARS);
    chunkEnd = includeTrailingLowSurrogate(text, chunkEnd);
    let windowEnd = Math.min(text.length, chunkEnd + overlapChars);
    windowEnd = includeTrailingLowSurrogate(text, windowEnd);

    const normalizedWindow = yield* normalizeSearchWindowWithOffsets(
      text,
      chunkStart,
      windowEnd,
      locale,
      observeWindow,
    );
    const matches: SearchTextMatch[] = [];
    let normalizedIndex = normalizedWindow.text.indexOf(normalizedQuery);
    while (normalizedIndex !== -1) {
      const normalizedEnd = normalizedIndex + normalizedQuery.length;
      const start = normalizedWindow.starts[normalizedIndex];
      const end = normalizedWindow.ends[normalizedEnd - 1];
      if (
        start !== undefined &&
        end !== undefined &&
        start < chunkEnd &&
        start >= nextAllowedStart
      ) {
        matches.push({ start, end });
        nextAllowedStart = Math.max(end, start + 1);
      }
      normalizedIndex = normalizedWindow.text.indexOf(
        normalizedQuery,
        Math.max(normalizedEnd, normalizedIndex + 1),
      );
    }

    yield matches;
    chunkStart = chunkEnd;
  }
}

function* normalizeSearchWindowWithOffsets(
  source: string,
  start: number,
  end: number,
  locale: string,
  observeWindow?: ObserveSearchWindow,
): Generator<SearchTextMatch[], NormalizedSearchWindow> {
  const windowText = source.slice(start, end);
  observeWindow?.(windowText);
  const normalizedParts: string[] = [];
  const starts: number[] = [];
  const ends: number[] = [];
  const localeLanguage = new Intl.Locale(locale).language;
  let sourceIndex = start;

  while (sourceIndex < end) {
    const codePoint = source.codePointAt(sourceIndex);
    if (codePoint === undefined) {
      break;
    }
    const unit = String.fromCodePoint(codePoint);
    const unitEnd = sourceIndex + unit.length;
    const normalizedUnit = yield* lowercaseSearchUnit(
      source,
      sourceIndex,
      unit,
      locale,
      localeLanguage,
    );
    normalizedParts.push(normalizedUnit);
    for (let index = 0; index < normalizedUnit.length; index += 1) {
      starts.push(sourceIndex);
      ends.push(unitEnd);
    }
    if (normalizedUnit.length === 0 && ends.length > 0) {
      ends[ends.length - 1] = unitEnd;
    }
    sourceIndex = unitEnd;
  }

  return {
    text: normalizedParts.join(""),
    starts,
    ends,
  };
}

type NormalizedSearchWindow = {
  text: string;
  starts: number[];
  ends: number[];
};

function* lowercaseSearchUnit(
  source: string,
  sourceIndex: number,
  unit: string,
  locale: string,
  localeLanguage: string,
): Generator<SearchTextMatch[], string> {
  if (unit === "\u03a3") {
    return (yield* isFinalSigma(source, sourceIndex)) ? "\u03c2" : "\u03c3";
  }
  if (localeLanguage === "tr" || localeLanguage === "az") {
    if (unit === "I") {
      return (yield* hasTurkicDotAboveAfter(source, sourceIndex + unit.length))
        ? "i"
        : "\u0131";
    }
    if (unit === "\u0130") {
      return "i";
    }
    if (
      unit === "\u0307" &&
      (yield* hasTurkicCapitalIBefore(source, sourceIndex))
    ) {
      return "";
    }
  }
  if (
    localeLanguage === "lt" &&
    (unit === "I" || unit === "J" || unit === "\u012e") &&
    (yield* hasLithuanianMoreAboveAfter(source, sourceIndex + unit.length))
  ) {
    return `${unit.toLocaleLowerCase(locale)}\u0307`;
  }
  return unit.toLocaleLowerCase(locale);
}

function* hasTurkicDotAboveAfter(
  text: string,
  fromIndex: number,
): Generator<SearchTextMatch[], boolean> {
  let index = fromIndex;
  let scannedChars = 0;
  while (index < text.length) {
    const character = characterAt(text, index);
    if (!character || !MARK_CHARACTER.test(character)) {
      return false;
    }
    if (character === "\u0307") {
      return true;
    }
    if (!allowsTurkicBeforeDotAcross(character)) {
      return false;
    }
    index += character.length;
    scannedChars += character.length;
    if (scannedChars >= SEARCH_TEXT_CHUNK_CHARS) {
      scannedChars = 0;
      yield [];
    }
  }
  return false;
}

function* hasTurkicCapitalIBefore(
  text: string,
  fromIndex: number,
): Generator<SearchTextMatch[], boolean> {
  let index = fromIndex;
  let scannedChars = 0;
  while (index > 0) {
    const previous = characterBefore(text, index);
    if (!previous || !MARK_CHARACTER.test(previous.character)) {
      return previous?.character === "I";
    }
    if (!allowsTurkicBeforeDotAcross(previous.character)) {
      return false;
    }
    scannedChars += previous.character.length;
    if (scannedChars >= SEARCH_TEXT_CHUNK_CHARS) {
      scannedChars = 0;
      yield [];
    }
    index = previous.index;
  }
  return false;
}

function allowsTurkicBeforeDotAcross(mark: string) {
  const cached = TURKIC_BEFORE_DOT_CACHE.get(mark);
  if (cached !== undefined) {
    return cached;
  }
  const normalized = `I${mark}\u0307`.toLocaleLowerCase("tr");
  const allows = normalized.startsWith("i") && !normalized.includes("\u0307");
  TURKIC_BEFORE_DOT_CACHE.set(mark, allows);
  return allows;
}

function* hasLithuanianMoreAboveAfter(
  text: string,
  fromIndex: number,
): Generator<SearchTextMatch[], boolean> {
  let index = fromIndex;
  let scannedChars = 0;
  while (index < text.length) {
    const character = characterAt(text, index);
    if (!character || !MARK_CHARACTER.test(character)) {
      return false;
    }
    if (isLithuanianMoreAboveMark(character)) {
      return true;
    }
    index += character.length;
    scannedChars += character.length;
    if (scannedChars >= SEARCH_TEXT_CHUNK_CHARS) {
      scannedChars = 0;
      yield [];
    }
  }
  return false;
}

function isLithuanianMoreAboveMark(mark: string) {
  const cached = LITHUANIAN_MORE_ABOVE_CACHE.get(mark);
  if (cached !== undefined) {
    return cached;
  }
  const normalized = `I${mark}`.toLocaleLowerCase("lt");
  const moreAbove = normalized.startsWith("i\u0307");
  LITHUANIAN_MORE_ABOVE_CACHE.set(mark, moreAbove);
  return moreAbove;
}

function characterAt(text: string, index: number) {
  const codePoint = text.codePointAt(index);
  return codePoint === undefined ? null : String.fromCodePoint(codePoint);
}

function characterBefore(text: string, index: number) {
  if (index <= 0) {
    return null;
  }
  const characterIndex =
    index >= 2 &&
    isLowSurrogate(text.charCodeAt(index - 1)) &&
    isHighSurrogate(text.charCodeAt(index - 2))
      ? index - 2
      : index - 1;
  const character = characterAt(text, characterIndex);
  return character ? { character, index: characterIndex } : null;
}

function resolvedSearchLocale() {
  return Intl.DateTimeFormat().resolvedOptions().locale;
}

function* isFinalSigma(
  text: string,
  sigmaIndex: number,
): Generator<SearchTextMatch[], boolean> {
  if (!(yield* hasCasedCharacterBefore(text, sigmaIndex))) {
    return false;
  }
  return !(yield* hasCasedCharacterAfter(text, sigmaIndex + 1));
}

function* hasCasedCharacterBefore(
  text: string,
  fromIndex: number,
): Generator<SearchTextMatch[], boolean> {
  let index = fromIndex;
  let scannedChars = 0;
  while (index > 0) {
    const characterStart =
      index >= 2 &&
      isLowSurrogate(text.charCodeAt(index - 1)) &&
      isHighSurrogate(text.charCodeAt(index - 2))
        ? index - 2
        : index - 1;
    const codePoint = text.codePointAt(characterStart);
    if (codePoint === undefined) {
      return false;
    }
    const character = String.fromCodePoint(codePoint);
    index = characterStart;
    if (CASE_IGNORABLE_CHARACTER.test(character)) {
      scannedChars += character.length;
      if (scannedChars >= SEARCH_TEXT_CHUNK_CHARS) {
        scannedChars = 0;
        yield [];
      }
      continue;
    }
    return CASED_CHARACTER.test(character);
  }
  return false;
}

function* hasCasedCharacterAfter(
  text: string,
  fromIndex: number,
): Generator<SearchTextMatch[], boolean> {
  let index = fromIndex;
  let scannedChars = 0;
  while (index < text.length) {
    const codePoint = text.codePointAt(index);
    if (codePoint === undefined) {
      return false;
    }
    const character = String.fromCodePoint(codePoint);
    if (CASE_IGNORABLE_CHARACTER.test(character)) {
      index += character.length;
      scannedChars += character.length;
      if (scannedChars >= SEARCH_TEXT_CHUNK_CHARS) {
        scannedChars = 0;
        yield [];
      }
      continue;
    }
    return CASED_CHARACTER.test(character);
  }
  return false;
}

function throwIfSearchAborted(signal: AbortSignal | undefined) {
  if (signal?.aborted) {
    throw new DOMException("Conversation search aborted", "AbortError");
  }
}

export function getNextConversationSearchIndex(
  currentIndex: number,
  resultCount: number,
  direction: -1 | 1,
) {
  if (resultCount <= 0) {
    return 0;
  }
  return (
    (((currentIndex + direction) % resultCount) + resultCount) % resultCount
  );
}

function* collectEntrySearchSources(
  entry: ConversationEntry,
): Generator<SearchTextSource> {
  yield* textSource("text", "Text", entry.text);
  yield* textSource("toolName", "Tool", entry.toolName);
  yield* textSource("toolStatus", "Status", entry.toolStatus);
  yield* textSource("toolOutput", "Output", entry.toolOutput?.text);
  const interAgentContentParts = entry.interAgent?.contentParts ?? [];
  if (interAgentContentParts.length === 0) {
    yield* textSource("toolDetails", "Details", entry.toolDetails);
  }
  for (const [index, part] of interAgentContentParts.entries()) {
    yield* textSource(
      part.type === "text"
        ? `inter-agent-content-${index}`
        : `inter-agent-image-${index}`,
      part.type === "text" ? "Inter-agent content" : "Attachment",
      part.type === "text" ? part.text : part.attachmentId,
    );
  }

  for (const [index, attachment] of entry.attachments.entries()) {
    const prefix = `attachment-${index}`;
    yield* textSource(`${prefix}-label`, "Attachment", attachment.label);
    yield* textSource(`${prefix}-url`, "Attachment URL", attachment.url);
    yield* textSource(`${prefix}-path`, "Attachment Path", attachment.path);
  }

  if (entry.kind !== "compact") {
    for (const [cellIndex, cell] of (entry.archivedCells ?? []).entries()) {
      for (const [entryIndex, archivedEntry] of cell.entries.entries()) {
        for (const source of collectEntrySearchSources(archivedEntry)) {
          yield {
            ...source,
            key: `archive-${cellIndex}-${entryIndex}-${source.key}`,
            label: `Archive ${source.label}`,
          };
        }
      }
    }
  }
}

function* textSource(
  key: string,
  label: string,
  value: string | null | undefined,
): Generator<SearchTextSource> {
  if (!value) {
    return;
  }
  yield { key, label, text: value };
}

function includeTrailingLowSurrogate(text: string, index: number) {
  if (
    index > 0 &&
    index < text.length &&
    isHighSurrogate(text.charCodeAt(index - 1)) &&
    isLowSurrogate(text.charCodeAt(index))
  ) {
    return index + 1;
  }
  return index;
}

function isHighSurrogate(value: number) {
  return value >= 0xd800 && value <= 0xdbff;
}

function isLowSurrogate(value: number) {
  return value >= 0xdc00 && value <= 0xdfff;
}

function buildSearchPreview(text: string, start: number, end: number) {
  const previewStart = Math.max(0, start - 36);
  const previewEnd = Math.min(text.length, end + 36);
  const prefix = previewStart > 0 ? "..." : "";
  const suffix = previewEnd < text.length ? "..." : "";
  return `${prefix}${text.slice(previewStart, previewEnd)}${suffix}`;
}
