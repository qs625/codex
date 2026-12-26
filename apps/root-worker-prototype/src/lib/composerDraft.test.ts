import test from "node:test";
import assert from "node:assert/strict";
import { localeStore } from "../i18n";
import { displayUiError, UiError } from "./shared";

import {
  annotationOnlyComposerDraft,
  clearComposerDraft,
  consumeSubmittedComposerDraft,
  getComposerDraft,
  hasComposerContent,
  isClearComposerCommand,
  isCompactComposerCommand,
  parseGoalComposerCommand,
  planSubmittedComposerDraftConsumption,
  removeConversationAnnotationSnapshot,
  updateComposerDraft,
  type ComposerDraft,
  type ComposerDraftsByThreadId,
} from "./composerDraft";
import type {
  AppDomAnnotationDraft,
  BrowserAnnotationDraft,
} from "./browserAnnotation";
import { upsertConversationAnnotationDraft } from "./browserAnnotation";

function makeImage(id: string) {
  return {
    id,
    name: `${id}.png`,
    mimeType: "image/png",
    byteSize: 3,
    bytes: new ArrayBuffer(3),
    previewUrl: `blob:${id}`,
  };
}

function makeFile(id: string) {
  const file = new File(["content"], "same-name.txt");
  return { id, name: file.name, file, byteSize: file.size };
}

test("File-only drafts are retained and consume submitted IDs without losing later files", () => {
  const first = makeFile("first");
  const second = makeFile("second");
  const submitted: ComposerDraft = { text: "", skills: [], images: [], files: [first] };
  const current = { ...submitted, files: [second, first] };
  const consumption = planSubmittedComposerDraftConsumption(current, submitted);
  assert.deepEqual(consumption.consumedFiles, [first]);
  assert.deepEqual(consumption.remainingDraft?.files, [second]);
  assert.equal(planSubmittedComposerDraftConsumption(submitted, submitted).remainingDraft, null);
  const removed = planSubmittedComposerDraftConsumption({ ...submitted, files: [] }, submitted);
  assert.deepEqual(removed.consumedFiles, []);
  assert.deepEqual(removed.remainingDraft?.files, []);
  const store = updateComposerDraft({}, "thread-a", () => current);
  assert.deepEqual(getComposerDraft(store, "thread-a").files, [second, first]);
  assert.equal(getComposerDraft(store, "thread-b").files, undefined);
});

test("files prevent slash text from being interpreted as standalone compact or goal commands", () => {
  for (const text of ["/compact", "/clear", "/goal objective"]) {
    const draft: ComposerDraft = { text, skills: [], images: [], files: [makeFile(text)] };
    assert.equal(isCompactComposerCommand(draft), false);
    assert.equal(isClearComposerCommand(draft), false);
    assert.equal(parseGoalComposerCommand(draft), null);
  }
});

function makeSubmittedDraft(): ComposerDraft {
  return {
    text: "send this",
    skills: [{ name: "review", path: "skills/review.md" }],
    images: [makeImage("image-1")],
  };
}

function makeBrowserAnnotation(
  annotationSessionId: string,
): BrowserAnnotationDraft {
  return {
    version: 1 as const,
    revision: 1,
    id: `draft-${annotationSessionId}`,
    threadId: "thread-a",
    source: {
      type: "browser_dom" as const,
      annotationSessionId,
      browserTabId: "browser-tab-1",
      page: {
        url: "https://example.com/settings",
        title: "Settings",
      },
    },
    comment: "Tighten this copy",
    createdAtMs: 1_700_000_000_000,
    selections: [
      {
        id: "selection-1",
        summary: "Save changes",
        selectorHint: "button#save",
        role: "button",
        bounds: { x: 10, y: 20, width: 120, height: 32 },
      },
    ],
  };
}

function makeAppAnnotation(): AppDomAnnotationDraft {
  return {
    version: 1 as const,
    revision: 1,
    id: "app-draft-1",
    threadId: "thread-a",
    source: {
      type: "app_dom" as const,
      surface: "morpheus_app" as const,
    },
    comment: "#1 Tighten this copy",
    createdAtMs: 1_700_000_000_001,
    selections: [
      {
        id: "app-selection-1",
        ordinal: 1,
        summary: "Composer",
        comment: "Tighten this copy",
        descriptor: {
          surface: "morpheus_app" as const,
          region: "conversation",
          tag: "textarea",
          role: null,
          label: "Composer",
          textExcerpt: null,
          ancestryHints: [],
        },
      },
    ],
  };
}

test("Browser and App annotations share an annotation-only composer envelope", () => {
  for (const annotation of [
    makeBrowserAnnotation("browser-session-1"),
    makeAppAnnotation(),
  ]) {
    assert.deepEqual(annotationOnlyComposerDraft(annotation), {
      text: "",
      skills: [],
      images: [],
      annotations: [annotation],
    });
  }
});

test("composer updates preserve prior App and Browser drafts and append new batches", () => {
  const appAnnotation = makeAppAnnotation();
  const firstBrowserAnnotation = makeBrowserAnnotation("browser-session-1");
  const secondBrowserAnnotation = makeBrowserAnnotation("browser-session-2");
  let drafts: ComposerDraftsByThreadId = {};

  for (const annotation of [
    appAnnotation,
    firstBrowserAnnotation,
    secondBrowserAnnotation,
  ]) {
    drafts = updateComposerDraft(drafts, "thread-a", (draft) => ({
      ...draft,
      annotations: upsertConversationAnnotationDraft(
        draft.annotations ?? [],
        annotation,
      ),
    }));
  }

  assert.deepEqual(drafts["thread-a"]?.annotations, [
    appAnnotation,
    firstBrowserAnnotation,
    secondBrowserAnnotation,
  ]);
  assert.deepEqual(
    upsertConversationAnnotationDraft(
      drafts["thread-a"]?.annotations ?? [],
      { ...appAnnotation, revision: appAnnotation.revision + 1 },
    ).map((annotation) => annotation.id),
    [appAnnotation.id, firstBrowserAnnotation.id, secondBrowserAnnotation.id],
  );
});

test("confirmed consumption reports exact annotation snapshots", () => {
  const appAnnotation = makeAppAnnotation();
  const browserAnnotation = makeBrowserAnnotation("browser-session-1");
  const draft = {
    text: "",
    skills: [],
    images: [],
    annotations: [appAnnotation, browserAnnotation],
  };
  const consumption = consumeSubmittedComposerDraft(
    { "thread-a": draft },
    "thread-a",
    draft,
  );

  assert.deepEqual(consumption.consumedAnnotations, [
    appAnnotation,
    browserAnnotation,
  ]);
});

test("direct annotation success removes only the matching saved snapshot", () => {
  const appAnnotation = makeAppAnnotation();
  const otherAnnotation = {
    ...makeAppAnnotation(),
    id: "app-draft-2",
    revision: 2,
  };
  const drafts = {
    "thread-a": {
      text: "Draft text stays here.",
      skills: [],
      images: [],
      annotations: [appAnnotation, otherAnnotation],
    },
  };

  assert.deepEqual(
    removeConversationAnnotationSnapshot(
      drafts,
      "thread-a",
      appAnnotation,
    ),
    {
      "thread-a": {
        text: "Draft text stays here.",
        skills: [],
        images: [],
        annotations: [otherAnnotation],
      },
    },
  );
  assert.equal(
    removeConversationAnnotationSnapshot(
      drafts,
      "thread-a",
      { ...appAnnotation, id: "missing" },
    ),
    drafts,
  );
  assert.equal(
    removeConversationAnnotationSnapshot(
      drafts,
      "thread-a",
      { ...appAnnotation, revision: appAnnotation.revision + 1 },
    ),
    drafts,
  );
});

test("keeps composer drafts isolated by thread", () => {
  let drafts: ComposerDraftsByThreadId = {};

  drafts = updateComposerDraft(drafts, "thread-a", (draft) => ({
    ...draft,
    text: "work on A",
  }));
  drafts = updateComposerDraft(drafts, "thread-b", (draft) => ({
    ...draft,
    text: "work on B",
  }));

  assert.equal(getComposerDraft(drafts, "thread-a").text, "work on A");
  assert.equal(getComposerDraft(drafts, "thread-b").text, "work on B");
  assert.equal(getComposerDraft(drafts, "thread-c").text, "");
});

test("clears only the selected thread draft", () => {
  let drafts: ComposerDraftsByThreadId = {};
  drafts = updateComposerDraft(drafts, "thread-a", (draft) => ({
    ...draft,
    text: "send this",
  }));
  drafts = updateComposerDraft(drafts, "thread-b", (draft) => ({
    ...draft,
    text: "keep this",
  }));

  drafts = clearComposerDraft(drafts, "thread-a");

  assert.equal(getComposerDraft(drafts, "thread-a").text, "");
  assert.equal(getComposerDraft(drafts, "thread-b").text, "keep this");
});

test("stores attachments and skills with the thread draft", () => {
  const drafts = updateComposerDraft({}, "thread-a", (draft) => ({
    ...draft,
    skills: [{ name: "review", path: "skills/review.md" }],
    images: [
      {
        id: "image-1",
        name: "screen.png",
        mimeType: "image/png",
        byteSize: 3,
        bytes: new ArrayBuffer(3),
        previewUrl: "blob:screen",
      },
    ],
  }));

  assert.deepEqual(getComposerDraft(drafts, "thread-a").skills, [
    { name: "review", path: "skills/review.md" },
  ]);
  assert.deepEqual(getComposerDraft(drafts, "thread-a").images, [
    {
      id: "image-1",
      name: "screen.png",
      mimeType: "image/png",
      byteSize: 3,
      bytes: new ArrayBuffer(3),
      previewUrl: "blob:screen",
    },
  ]);
});

test("consumes an equivalent submitted draft with a new reference", () => {
  const submitted = makeSubmittedDraft();
  const current = {
    text: submitted.text,
    skills: submitted.skills.map((skill) => ({ ...skill })),
    images: submitted.images.map((image) => ({ ...image })),
  };

  const consumption = planSubmittedComposerDraftConsumption(
    current,
    submitted,
  );

  assert.equal(consumption.remainingDraft, null);
  assert.deepEqual(consumption.consumedImages, current.images);
});

test("consumes an unchanged submitted draft with the same reference", () => {
  const submitted = makeSubmittedDraft();
  const drafts = { "thread-a": submitted };

  const consumption = consumeSubmittedComposerDraft(
    drafts,
    "thread-a",
    submitted,
  );

  assert.equal(consumption.draftsByThreadId["thread-a"], undefined);
  assert.deepEqual(consumption.consumedImages, submitted.images);
});

test("consumes only submitted browser annotations while preserving later ones", () => {
  const submittedAnnotation = makeBrowserAnnotation("annotation-1");
  const addedAnnotation = makeBrowserAnnotation("annotation-2");
  const submitted: ComposerDraft = {
    text: "",
    skills: [],
    images: [],
    annotations: [submittedAnnotation],
  };
  const consumption = planSubmittedComposerDraftConsumption(
    {
      ...submitted,
      annotations: [submittedAnnotation, addedAnnotation],
    },
    submitted,
  );

  assert.deepEqual(consumption.remainingDraft?.annotations, [
    addedAnnotation,
  ]);
});

test("preserves browser annotations when the submitted prefix no longer matches", () => {
  const submittedAnnotation = makeBrowserAnnotation("annotation-1");
  const replacementAnnotation = makeBrowserAnnotation("annotation-2");
  const submitted: ComposerDraft = {
    text: "",
    skills: [],
    images: [],
    annotations: [submittedAnnotation],
  };
  const current: ComposerDraft = {
    ...submitted,
    annotations: [replacementAnnotation],
  };

  assert.equal(
    planSubmittedComposerDraftConsumption(current, submitted).remainingDraft,
    current,
  );
});

test("consumes accepted fields while preserving a revised annotation and suffix", () => {
  const submitted = makeSubmittedDraft();
  const submittedAnnotation = makeBrowserAnnotation("annotation-1");
  const revisedAnnotation = {
    ...submittedAnnotation,
    revision: submittedAnnotation.revision + 1,
    comment: "Edited while the send was pending",
  };
  const addedAnnotation = makeBrowserAnnotation("annotation-2");
  submitted.annotations = [submittedAnnotation];
  const current: ComposerDraft = {
    text: `${submitted.text} and keep this`,
    skills: [...submitted.skills],
    images: [...submitted.images],
    annotations: [revisedAnnotation, addedAnnotation],
  };

  const consumption = planSubmittedComposerDraftConsumption(
    current,
    submitted,
  );

  assert.deepEqual(consumption.remainingDraft, {
    text: " and keep this",
    skills: [],
    images: [],
    annotations: [revisedAnnotation, addedAnnotation],
  });
  assert.deepEqual(consumption.consumedImages, submitted.images);
  assert.deepEqual(consumption.consumedAnnotations, []);
});

test("consumes only the submitted prefix added before a send completes", () => {
  const submitted = makeSubmittedDraft();
  const addedImage = makeImage("image-2");
  const addedSkill = { name: "test", path: "skills/test.md" };
  const submittedAnnotation = makeBrowserAnnotation("annotation-1");
  const addedAnnotation = makeBrowserAnnotation("annotation-2");
  submitted.annotations = [submittedAnnotation];
  const current = {
    text: `${submitted.text} and keep this`,
    skills: [...submitted.skills, addedSkill],
    images: [...submitted.images, addedImage],
    annotations: [submittedAnnotation, addedAnnotation],
  };

  const consumption = planSubmittedComposerDraftConsumption(
    current,
    submitted,
  );

  assert.deepEqual(consumption.remainingDraft, {
    text: " and keep this",
    skills: [addedSkill],
    images: [addedImage],
    annotations: [addedAnnotation],
  });
  assert.deepEqual(consumption.consumedImages, [submitted.images[0]]);
  assert.equal(consumption.remainingDraft?.skills[0], addedSkill);
  assert.equal(consumption.remainingDraft?.images[0], addedImage);
});

test("reconciles each submitted field independently", () => {
  const submitted = makeSubmittedDraft();
  const editedText = {
    ...submitted,
    text: "replace this instead",
  };
  const reorderedSkills = {
    ...submitted,
    skills: [
      { name: "test", path: "skills/test.md" },
      ...submitted.skills,
    ],
  };
  const replacedImages = {
    ...submitted,
    images: [makeImage("replacement"), ...submitted.images],
  };

  assert.deepEqual(
    planSubmittedComposerDraftConsumption(editedText, submitted),
    {
      remainingDraft: {
        text: editedText.text,
        skills: [],
        images: [],
      },
      consumedImages: submitted.images,
      consumedFiles: [],
      consumedAnnotations: [],
    },
  );
  assert.deepEqual(
    planSubmittedComposerDraftConsumption(reorderedSkills, submitted),
    {
      remainingDraft: {
        text: "",
        skills: reorderedSkills.skills,
        images: [],
      },
      consumedImages: submitted.images,
      consumedFiles: [],
      consumedAnnotations: [],
    },
  );
  assert.deepEqual(
    planSubmittedComposerDraftConsumption(replacedImages, submitted),
    {
      remainingDraft: {
        text: "",
        skills: [],
        images: replacedImages.images,
      },
      consumedImages: [],
      consumedFiles: [],
      consumedAnnotations: [],
    },
  );
});

test("consumes only the submitted thread and reports exactly removed images", () => {
  const submitted = makeSubmittedDraft();
  const retainedImage = makeImage("image-2");
  const otherThreadDraft = {
    text: "keep other thread",
    skills: [],
    images: [makeImage("other-image")],
  };
  const drafts = {
    "thread-a": {
      text: `${submitted.text} plus new input`,
      skills: submitted.skills,
      images: [...submitted.images, retainedImage],
    },
    "thread-b": otherThreadDraft,
  };

  const consumption = consumeSubmittedComposerDraft(
    drafts,
    "thread-a",
    submitted,
  );

  assert.deepEqual(consumption.draftsByThreadId["thread-a"], {
    text: " plus new input",
    skills: [],
    images: [retainedImage],
  });
  assert.equal(consumption.draftsByThreadId["thread-b"], otherThreadDraft);
  assert.deepEqual(consumption.consumedImages, [submitted.images[0]]);
});

test("independently consumes matched fields from the draft store", () => {
  const submitted = makeSubmittedDraft();
  const drafts = {
    "thread-a": {
      ...submitted,
      text: "edited while sending",
    },
  };

  const consumption = consumeSubmittedComposerDraft(
    drafts,
    "thread-a",
    submitted,
  );

  assert.deepEqual(consumption.draftsByThreadId["thread-a"], {
    text: "edited while sending",
    skills: [],
    images: [],
  });
  assert.deepEqual(consumption.consumedImages, submitted.images);
});

test("keeps the draft store reference when no submitted field can be matched", () => {
  const submitted = makeSubmittedDraft();
  const drafts = {
    "thread-a": {
      text: "edited while sending",
      skills: [{ name: "replacement", path: "skills/replacement.md" }],
      images: [makeImage("replacement")],
    },
  };

  const consumption = consumeSubmittedComposerDraft(
    drafts,
    "thread-a",
    submitted,
  );

  assert.equal(consumption.draftsByThreadId, drafts);
  assert.deepEqual(consumption.consumedImages, []);
});

test("detects clear command only when the draft has no attachments", () => {
  assert.equal(
    isClearComposerCommand({
      text: " /clear ",
      skills: [],
      images: [],
    }),
    true,
  );
  assert.equal(
    isClearComposerCommand({
      text: "/clear",
      skills: [{ name: "review", path: "skills/review.md" }],
      images: [],
    }),
    false,
  );
  assert.equal(
    isClearComposerCommand({
      text: "/clear",
      skills: [],
      images: [
        {
          id: "image-1",
          name: "screen.png",
          mimeType: "image/png",
          byteSize: 3,
          bytes: new ArrayBuffer(3),
          previewUrl: "blob:screen",
        },
      ],
    }),
    false,
  );
});

test("detects only exact compact command without attachments", () => {
  assert.equal(
    isCompactComposerCommand({
      text: " /compact ",
      skills: [],
      images: [],
    }),
    true,
  );
  assert.equal(
    isCompactComposerCommand({
      text: "/compact now",
      skills: [],
      images: [],
    }),
    false,
  );
  assert.equal(
    isCompactComposerCommand({
      text: "/compact",
      skills: [{ name: "review", path: "skills/review.md" }],
      images: [],
    }),
    false,
  );
  assert.equal(
    isCompactComposerCommand({
      text: "/compact",
      skills: [],
      images: [makeImage("compact-context")],
    }),
    false,
  );
  assert.equal(
    isCompactComposerCommand({
      text: "/compact",
      skills: [],
      images: [],
      annotations: [makeBrowserAnnotation("compact-context")],
    }),
    false,
  );
});

test("compact snapshot consumption preserves edits made while the RPC is pending", () => {
  const submitted = {
    text: "/compact",
    skills: [],
    images: [],
  };
  const drafts = {
    "thread-a": {
      text: "/compact\nnew work",
      skills: [],
      images: [],
    },
  };

  const consumption = consumeSubmittedComposerDraft(
    drafts,
    "thread-a",
    submitted,
  );

  assert.deepEqual(consumption.draftsByThreadId["thread-a"], {
    text: "\nnew work",
    skills: [],
    images: [],
  });
});

test("detects goal cancel command only when the draft has no attachments", () => {
  assert.deepEqual(
    parseGoalComposerCommand({
      text: " /goal cancel ",
      skills: [],
      images: [],
    }),
    { type: "clear" },
  );
  assert.deepEqual(
    parseGoalComposerCommand({
      text: "/cancel-goal",
      skills: [],
      images: [],
    }),
    { type: "clear" },
  );
  assert.equal(
    parseGoalComposerCommand({
      text: "/goal cancel",
      skills: [{ name: "review", path: "skills/review.md" }],
      images: [],
    }),
    null,
  );
});

test("parses goal commands before sending", () => {
  assert.deepEqual(
    parseGoalComposerCommand({
      text: "/goal Ship goal command actions",
      skills: [],
      images: [],
    }),
    {
      type: "set",
      objective: "Ship goal command actions",
      status: "active",
    },
  );
  assert.deepEqual(
    parseGoalComposerCommand({
      text: "/goal pause",
      skills: [],
      images: [],
    }),
    {
      type: "status",
      status: "paused",
    },
  );
  assert.deepEqual(
    parseGoalComposerCommand({
      text: "/goal resume",
      skills: [],
      images: [],
    }),
    {
      type: "status",
      status: "active",
    },
  );
  assert.deepEqual(
    parseGoalComposerCommand({
      text: "/goal clear",
      skills: [],
      images: [],
    }),
    {
      type: "clear",
    },
  );
});

test("parses only exact goal action commands as actions", () => {
  assert.deepEqual(
    parseGoalComposerCommand({
      text: "/goal pause this migration",
      skills: [],
      images: [],
    }),
    {
      type: "set",
      objective: "pause this migration",
      status: "active",
    },
  );
  assert.equal(
    parseGoalComposerCommand({
      text: "/goal pause",
      skills: [{ name: "review", path: "skills/review.md" }],
      images: [],
    }),
    null,
  );
});

test("parses empty goal objective as invalid command", () => {
  const previousLocale = localeStore.getSnapshot().preference;
  try {
    for (const text of ["/goal", "/goal "]) {
      localeStore.setPreference("en");
      const command = parseGoalComposerCommand({ text, skills: [], images: [] });
      assert.ok(command?.type === "invalid");
      assert.ok(command.message instanceof UiError);
      const sameError = command.message;
      for (const locale of ["zh-CN", "en"] as const) {
        localeStore.setPreference(locale);
        assert.equal(displayUiError(sameError), locale === "en"
          ? "Enter a goal objective." : "请输入目标。");
        assert.equal(sameError.message, "Enter a goal objective.");
        assert.equal(command.message, sameError);
      }
    }
  } finally { localeStore.setPreference(previousLocale); }
});

test("hasComposerContent treats whitespace-only text as empty and any attachment as content", () => {
  const empty: ComposerDraft = { text: "   \n", skills: [], images: [] };
  assert.equal(hasComposerContent(empty), false);
  assert.equal(hasComposerContent({ ...empty, text: " hi " }), true);
  assert.equal(hasComposerContent({ ...empty, images: [makeImage("a")] }), true);
  assert.equal(
    hasComposerContent({ ...empty, skills: [{ name: "review", path: "skills/review.md" }] }),
    true,
  );
  assert.equal(hasComposerContent({ ...empty, files: [makeImage("file") as never] }), true);
  assert.equal(hasComposerContent({ ...empty, annotations: [{ id: "a" } as never] }), true);
});
