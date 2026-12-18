"use strict";

// Client-owned `request_user_input` tool, published by the in-process
// `morpheus_browser` MCP server (`browserMcpTools.cjs`).
//
// The model asks the user one to three short questions; the Electron main
// process hands them to the renderer, which renders the question UI and posts
// the user's answers back. Nothing here is persisted: the client only brokers
// one pending prompt and returns the typed answer payload.

const REQUEST_USER_INPUT_TOOL_NAME = "request_user_input";

const MAX_QUESTIONS = 3;
const MAX_ID_CHARS = 64;
const MAX_HEADER_CHARS = 40;
const MAX_QUESTION_CHARS = 400;
const MAX_OPTIONS = 8;
const MAX_LABEL_CHARS = 80;
const MAX_DESCRIPTION_CHARS = 240;

const requestUserInputTool = {
  name: REQUEST_USER_INPUT_TOOL_NAME,
  description:
    "Ask the user one to three short questions in the Morpheus client UI and wait for their answers. " +
    "Use it only for decisions that materially change the work, for confirming an important assumption, " +
    "or for information that cannot be discovered from local context; do not ask for file uploads or screenshots. " +
    "Each question has `id`, `header`, `question`, and optional `options` (2-3 mutually exclusive choices; put the " +
    "recommended option first and suffix its label with \"(Recommended)\"). When `options` is omitted the user gets a " +
    "free-form text answer. Set `isOther` when an option question should also accept a free-form answer; set `isSecret` " +
    "for secrets such as tokens or passwords (the client masks the input). Answers are returned as " +
    "`{ answers: { <questionId>: { answers: string[] } } }`: the selected option label, plus `user_note: <text>` when the " +
    "user typed a free-form answer or notes. If the user cancels, the window closes, or the call is cancelled, the tool " +
    "returns a typed error instead of hanging. Prefer one question; never exceed three.",
  inputSchema: {
    type: "object",
    properties: {
      questions: {
        type: "array",
        minItems: 1,
        maxItems: MAX_QUESTIONS,
        description: "Questions to show the user. Prefer 1 and do not exceed 3.",
        items: {
          type: "object",
          additionalProperties: false,
          required: ["id", "header", "question"],
          properties: {
            id: {
              type: "string",
              minLength: 1,
              maxLength: MAX_ID_CHARS,
              description: "Stable identifier for mapping answers (snake_case).",
            },
            header: {
              type: "string",
              minLength: 1,
              maxLength: MAX_HEADER_CHARS,
              description: "Short header label shown in the UI (12 or fewer chars).",
            },
            question: {
              type: "string",
              minLength: 1,
              maxLength: MAX_QUESTION_CHARS,
              description: "Single-sentence prompt shown to the user.",
            },
            options: {
              type: "array",
              minItems: 1,
              maxItems: MAX_OPTIONS,
              description:
                "Optional mutually exclusive choices. Put the recommended option first and suffix its label with \"(Recommended)\". Do not include an \"Other\" option; set `isOther` instead.",
              items: {
                type: "object",
                additionalProperties: false,
                required: ["label", "description"],
                properties: {
                  label: { type: "string", minLength: 1, maxLength: MAX_LABEL_CHARS },
                  description: { type: "string", maxLength: MAX_DESCRIPTION_CHARS },
                },
              },
            },
            isOther: {
              type: "boolean",
              default: false,
              description:
                "When true and `options` is present, the client adds a free-form \"Other\" choice.",
            },
            isSecret: {
              type: "boolean",
              default: false,
              description:
                "When true, the client masks typed input (use for tokens, passwords, and other secrets).",
            },
          },
        },
      },
    },
    required: ["questions"],
    additionalProperties: false,
  },
  annotations: {
    title: "Request user input",
    readOnlyHint: true,
    destructiveHint: false,
    idempotentHint: false,
    openWorldHint: false,
  },
};

function invalid(message) {
  return { error: message };
}

function boundedText(value, maxChars) {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > maxChars) return null;
  return trimmed;
}

// Validate and normalize the model-supplied questions. Returns either
// `{ questions }` or `{ error }`; nothing here throws.
function normalizeQuestions(input) {
  if (!input || typeof input !== "object" || Array.isArray(input)) {
    return invalid("request_user_input expects an object argument.");
  }
  const rawQuestions = input.questions;
  if (!Array.isArray(rawQuestions) || rawQuestions.length === 0) {
    return invalid("questions must be a non-empty array.");
  }
  if (rawQuestions.length > MAX_QUESTIONS) {
    return invalid(`request_user_input accepts at most ${MAX_QUESTIONS} questions.`);
  }
  const seenIds = new Set();
  const questions = [];
  for (let index = 0; index < rawQuestions.length; index += 1) {
    const raw = rawQuestions[index];
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
      return invalid(`questions[${index}] must be an object.`);
    }
    const id = boundedText(raw.id, MAX_ID_CHARS);
    if (!id) {
      return invalid(`questions[${index}].id must be a non-empty string of at most ${MAX_ID_CHARS} characters.`);
    }
    if (seenIds.has(id)) {
      return invalid(`questions[${index}].id duplicates another question id.`);
    }
    seenIds.add(id);
    const header = boundedText(raw.header, MAX_HEADER_CHARS);
    if (!header) {
      return invalid(`questions[${index}].header must be a non-empty string of at most ${MAX_HEADER_CHARS} characters.`);
    }
    const question = boundedText(raw.question, MAX_QUESTION_CHARS);
    if (!question) {
      return invalid(`questions[${index}].question must be a non-empty string of at most ${MAX_QUESTION_CHARS} characters.`);
    }
    for (const flag of ["isOther", "isSecret"]) {
      if (raw[flag] !== undefined && typeof raw[flag] !== "boolean") {
        return invalid(`questions[${index}].${flag} must be a boolean.`);
      }
    }
    let options = null;
    if (raw.options !== undefined && raw.options !== null) {
      if (!Array.isArray(raw.options) || raw.options.length === 0) {
        return invalid(`questions[${index}].options must be a non-empty array when provided.`);
      }
      if (raw.options.length > MAX_OPTIONS) {
        return invalid(`questions[${index}].options accepts at most ${MAX_OPTIONS} entries.`);
      }
      const seenLabels = new Set();
      options = [];
      for (let optionIndex = 0; optionIndex < raw.options.length; optionIndex += 1) {
        const rawOption = raw.options[optionIndex];
        if (!rawOption || typeof rawOption !== "object" || Array.isArray(rawOption)) {
          return invalid(`questions[${index}].options[${optionIndex}] must be an object.`);
        }
        const label = boundedText(rawOption.label, MAX_LABEL_CHARS);
        if (!label) {
          return invalid(`questions[${index}].options[${optionIndex}].label must be a non-empty string of at most ${MAX_LABEL_CHARS} characters.`);
        }
        if (seenLabels.has(label)) {
          return invalid(`questions[${index}].options[${optionIndex}].label duplicates another option label.`);
        }
        seenLabels.add(label);
        const description =
          typeof rawOption.description === "string"
            ? rawOption.description.trim().slice(0, MAX_DESCRIPTION_CHARS)
            : "";
        options.push({ label, description });
      }
    }
    questions.push({
      id,
      header,
      question,
      options,
      isOther: raw.isOther === true,
      isSecret: raw.isSecret === true,
    });
  }
  return { questions };
}

function okResult(answers) {
  const payload = { answers };
  return {
    isError: false,
    content: [{ type: "text", text: JSON.stringify(payload) }],
    structuredContent: payload,
  };
}

function errorResult(code, message) {
  const error = { code, message };
  return {
    isError: true,
    content: [{ type: "text", text: JSON.stringify({ error }) }],
    structuredContent: { error },
  };
}

// Execute one `request_user_input` call. `adapter.requestUserInput` owns the
// renderer round trip; this wrapper only validates input and shapes the typed
// MCP result. Nothing throws into the MCP transport.
async function executeUserInputTool(input, { threadId, signal, adapter } = {}) {
  const normalized = normalizeQuestions(input);
  if (normalized.error) {
    return errorResult("invalid_arguments", normalized.error);
  }
  if (typeof threadId !== "string" || !threadId.trim()) {
    return errorResult("thread_required", "Core thread metadata is required.");
  }
  if (typeof adapter?.requestUserInput !== "function") {
    return errorResult("unavailable", "User input is unavailable: requestUserInput is not wired.");
  }
  try {
    const answers = await adapter.requestUserInput({
      threadId,
      questions: normalized.questions,
      signal,
    });
    if (!answers || typeof answers !== "object" || Array.isArray(answers)) {
      return errorResult("invalid_response", "The client returned a malformed answer payload.");
    }
    return okResult(answers);
  } catch (error) {
    const code = typeof error?.code === "string" && error.code ? error.code : "request_failed";
    const message = error instanceof Error && error.message ? error.message : "User input request failed.";
    return errorResult(code, message);
  }
}

module.exports = {
  REQUEST_USER_INPUT_TOOL_NAME,
  requestUserInputTool,
  normalizeQuestions,
  executeUserInputTool,
};
