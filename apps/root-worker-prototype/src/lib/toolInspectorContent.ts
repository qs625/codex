import type { InspectableToolItem } from "./toolInspector";
import { markdownImageTargetKind } from "./markdown";
import { objectOrNull } from "./conversationFormatting";

export type InspectorPart =
  | { type: "text"; text: string }
  | { type: "image"; src: string; detail?: string; attachmentId?: string };

export function inspectorCode(item: InspectableToolItem, parameters: unknown) {
  if (item.type !== "builtinToolCall" || !["exec", "functions.exec"].includes(item.tool)) return null;
  const code = objectOrNull(parameters)?.code;
  return typeof code === "string" ? code : null;
}

export function inspectorCapturedPatch(item: InspectableToolItem, parameters: unknown) {
  if (item.type !== "builtinToolCall" || !["apply_patch", "functions.apply_patch"].includes(item.tool)) return null;
  const input = objectOrNull(parameters)?.input;
  return typeof input === "string" ? input : null;
}

export function supportedInspectorImageSource(value: unknown): string | null {
  if (typeof value !== "string" || value === "[REDACTED]") return null;
  if (markdownImageTargetKind(value) === "remote") return value;
  // Same conservative raster data URL formats used by generated-image previews.
  // Reuse the recorded URL verbatim; never manufacture one from MCP base64.
  const match = /^data:image\/(?:png|jpe?g|webp);base64,([A-Za-z0-9+/]+={0,2})$/i.exec(value);
  return match && match[1].length % 4 === 0 ? value : null;
}

/**
 * A single tool result often arrives as several adjacent text parts (for
 * example exec/exec_command returning a "Script completed" header and the
 * body as two input_text blocks). Joining them with a newline keeps the
 * recorded bytes and renders one continuous text block instead of splitting
 * one result into several.
 */
export function mergeInspectorTextParts(parts: InspectorPart[]): InspectorPart[] {
  const merged: InspectorPart[] = [];
  for (const part of parts) {
    const previous = merged.at(-1);
    if (part.type === "text" && previous?.type === "text") {
      merged[merged.length - 1] = { type: "text", text: `${previous.text}
${part.text}` };
    } else {
      merged.push(part);
    }
  }
  return merged;
}

export function inspectorContentParts(
  item: InspectableToolItem,
  redactedResult: unknown,
): InspectorPart[] | null {
  let parts: unknown;
  let shape: "native" | "exec" | "dynamic" | "mcp";
  const result = objectOrNull(redactedResult);
  if (item.type === "builtinToolCall" && ["exec", "functions.exec"].includes(item.tool)) {
    parts = result?.content;
    shape = "exec";
  } else if (item.type === "builtinToolCall" && ["view_image", "functions.view_image"].includes(item.tool)
    && result?.type === "function_call_output"
    && typeof result.call_id === "string") {
    parts = result.output;
    shape = "native";
  } else if (item.type === "dynamicToolCall") {
    parts = redactedResult;
    shape = "dynamic";
  } else if (item.type === "mcpToolCall") {
    parts = result?.content;
    shape = "mcp";
  } else return null;
  if (typeof parts === "string") return [{ type: "text", text: parts }];
  if (!Array.isArray(parts)) return null;
  const projected: InspectorPart[] = [];
  for (const value of parts) {
    const part = objectOrNull(value);
    if (!part) return null;
    const textType = shape === "dynamic" ? "inputText"
      : shape === "mcp" ? "text" : "input_text";
    const imageType = shape === "dynamic" ? "inputImage"
      : "input_image";
    if (part.type === textType && typeof part.text === "string") {
      projected.push({ type: "text", text: part.text });
    } else if (shape !== "mcp" && part.type === imageType) {
      const src = supportedInspectorImageSource(shape === "dynamic" ? part.imageUrl : part.image_url);
      if (!src) return null;
      projected.push({
        type: "image", src,
        ...(typeof part.detail === "string" ? { detail: part.detail } : {}),
        ...(typeof part.attachment_id === "string" ? { attachmentId: part.attachment_id } : {}),
      });
    } else return null; // Unknown siblings retain the entire generic audit, not a filtered success.
  }
  return mergeInspectorTextParts(projected);
}

type CodeToken = { kind: "plain" | "comment" | "string" | "keyword" | "number"; text: string };

/** Bounded, lexical color only: no execution, HTML, formatting or parser recovery. */
export function inspectorJavaScriptTokens(code: string): CodeToken[] {
  if (code.length > 100_000) return [{ kind: "plain", text: code }];
  const tokens: CodeToken[] = [];
  const keywords = new Set("const let var async await return if else for while function new throw try catch true false null undefined import from export class".split(" "));
  let plainStart = 0;
  let index = 0;
  while (index < code.length) {
    const start = index;
    let kind: CodeToken["kind"] = "plain";
    const char = code[index];
    if (code.startsWith("//", index)) {
      index += 2;
      while (index < code.length && code[index] !== "\r" && code[index] !== "\n") index++;
      kind = "comment";
    } else if (code.startsWith("/*", index)) {
      const end = code.indexOf("*/", index + 2);
      index = end < 0 ? code.length : end + 2;
      kind = "comment";
    } else if (char === "'" || char === '"' || char === "`") {
      index++;
      while (index < code.length) {
        if (code[index] === "\\") { index = Math.min(code.length, index + 2); continue; }
        if (code[index++] === char) break;
      }
      kind = "string";
    } else if (/[A-Za-z_$]/.test(char)) {
      index++;
      while (index < code.length && /[A-Za-z0-9_$]/.test(code[index])) index++;
      if (keywords.has(code.slice(start, index))) kind = "keyword";
    } else if (/[0-9]/.test(char)) {
      index++;
      while (index < code.length && /[0-9.]/.test(code[index])) index++;
      kind = "number";
    } else index++;
    if (kind !== "plain") {
      if (start > plainStart) tokens.push({ kind: "plain", text: code.slice(plainStart, start) });
      tokens.push({ kind, text: code.slice(start, index) });
      plainStart = index;
    }
  }
  if (plainStart < code.length) tokens.push({ kind: "plain", text: code.slice(plainStart) });
  return tokens;
}
