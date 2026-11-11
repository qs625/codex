import { useEffect, useLayoutEffect, useState } from "react";

import type { FilePreview } from "../types";
import { UiError } from "../lib/shared";
import { filesText } from "../i18n/catalogs/files";

export type FilePreviewEditState = {
  mode: "readonly" | "editing" | "saving";
  path: string | null;
  baseContent: string;
  draft: string;
  error: string | UiError | null;
};

export function initialFilePreviewEditState(): FilePreviewEditState {
  return {
    mode: "readonly",
    path: null,
    baseContent: "",
    draft: "",
    error: null,
  };
}

export function syncFilePreviewEditState(
  state: FilePreviewEditState,
  preview: FilePreview | null,
  editability: boolean | "empty" | "image" | "pdf" | "markdown" | "editor",
): FilePreviewEditState {
  const editable =
    typeof editability === "boolean"
      ? editability
      : editability === "editor" || editability === "markdown";
  if (!preview || !editable) {
    return initialFilePreviewEditState();
  }
  if (state.path !== preview.path) {
    return {
      mode: "readonly",
      path: preview.path,
      baseContent: preview.content,
      draft: preview.content,
      error: null,
    };
  }
  if (state.mode === "readonly" && state.baseContent !== preview.content) {
    return {
      ...state,
      baseContent: preview.content,
      draft: preview.content,
      error: null,
    };
  }
  return state;
}

export function beginFilePreviewEdit(
  state: FilePreviewEditState,
): FilePreviewEditState {
  if (!state.path || state.mode === "saving") {
    return state;
  }
  return {
    ...state,
    mode: "editing",
    draft: state.baseContent,
    error: null,
  };
}

export function updateFilePreviewDraft(
  state: FilePreviewEditState,
  draft: string,
): FilePreviewEditState {
  if (state.mode !== "editing") {
    return state;
  }
  return { ...state, draft, error: null };
}

export function cancelFilePreviewEdit(
  state: FilePreviewEditState,
): FilePreviewEditState {
  return {
    ...state,
    mode: "readonly",
    draft: state.baseContent,
    error: null,
  };
}

export function beginFilePreviewSave(
  state: FilePreviewEditState,
): FilePreviewEditState {
  if (state.mode !== "editing") {
    return state;
  }
  return { ...state, mode: "saving", error: null };
}

export function completeFilePreviewSave(
  state: FilePreviewEditState,
  content: string,
): FilePreviewEditState {
  return {
    ...state,
    mode: "readonly",
    baseContent: content,
    draft: content,
    error: null,
  };
}

export function failFilePreviewSave(
  state: FilePreviewEditState,
  error: string | UiError,
): FilePreviewEditState {
  return {
    ...state,
    mode: "editing",
    error,
  };
}

function toFilePreviewSaveError(error: unknown) {
  if (error instanceof Error) {
    return error.message;
  }
  if (typeof error === "string") {
    return error;
  }
  return new UiError("Failed to save file.", () => filesText()("saveFailed"));
}

type FilePreviewEditConfiguration = {
  editable: boolean;
  onPreviewUpdated: (preview: FilePreview, rootId: string | null) => void;
  preview: FilePreview | null;
  previewRootId: string | null;
};

export function createFilePreviewEditLifecycle({
  writeLocalFile,
}: {
  writeLocalFile: Window["codexDesktop"]["writeLocalFile"];
}) {
  let configuration: FilePreviewEditConfiguration | null = null;
  let state = initialFilePreviewEditState();
  let onPublish: ((state: FilePreviewEditState) => void) | null = null;

  function configure(
    nextConfiguration: FilePreviewEditConfiguration,
    publish: (state: FilePreviewEditState) => void,
  ) {
    configuration = nextConfiguration;
    onPublish = publish;
  }

  function publish(nextState: FilePreviewEditState) {
    state = nextState;
    onPublish?.(state);
  }

  function synchronizePreview(preview: FilePreview | null, editable: boolean) {
    publish(syncFilePreviewEditState(state, preview, editable));
  }

  function beginEdit() {
    const nextState = configuration
      ? syncFilePreviewEditState(
          state,
          configuration.preview,
          configuration.editable,
        )
      : state;
    publish(beginFilePreviewEdit(nextState));
  }

  function updateDraft(draft: string) {
    publish(updateFilePreviewDraft(state, draft));
  }

  function cancelEdit() {
    publish(cancelFilePreviewEdit(state));
  }

  async function save() {
    const saveConfiguration = configuration;
    if (
      !saveConfiguration?.preview ||
      !saveConfiguration.editable ||
      state.mode !== "editing" ||
      state.path !== saveConfiguration.preview.path ||
      state.draft === state.baseContent
    ) {
      return;
    }

    const { onPreviewUpdated, preview, previewRootId } = saveConfiguration;
    const draft = state.draft;
    publish(beginFilePreviewSave(state));
    try {
      await writeLocalFile(preview.path, draft);
      const updatedPreview = { ...preview, content: draft };
      onPreviewUpdated(updatedPreview, previewRootId);
      if (state.path === preview.path) {
        publish(completeFilePreviewSave(state, draft));
      }
    } catch (error) {
      if (state.path === preview.path) {
        publish(failFilePreviewSave(state, toFilePreviewSaveError(error)));
      }
    }
  }

  return {
    beginEdit,
    cancelEdit,
    configure,
    save,
    synchronizePreview,
    updateDraft,
  };
}

export function useFilePreviewEditController({
  editable,
  onPreviewUpdated,
  preview,
  previewRootId,
}: FilePreviewEditConfiguration) {
  const [editState, setEditState] = useState<FilePreviewEditState>(() =>
    initialFilePreviewEditState(),
  );
  const [lifecycle] = useState(() =>
    createFilePreviewEditLifecycle({
      writeLocalFile: (...args) => window.codexDesktop.writeLocalFile(...args),
    }),
  );

  useLayoutEffect(() => {
    lifecycle.configure(
      { editable, onPreviewUpdated, preview, previewRootId },
      setEditState,
    );
  }, [editable, lifecycle, onPreviewUpdated, preview, previewRootId]);

  useEffect(() => {
    lifecycle.synchronizePreview(preview, editable);
  }, [editable, lifecycle, preview]);

  return {
    cancelEdit: lifecycle.cancelEdit,
    editState,
    isDirty:
      editable &&
      editState.path === preview?.path &&
      editState.draft !== editState.baseContent,
    isEditing: editState.mode === "editing",
    isSaving: editState.mode === "saving",
    previewDraft:
      editable && editState.path === preview?.path
        ? editState.draft
        : (preview?.content ?? ""),
    save: lifecycle.save,
    startEditing: lifecycle.beginEdit,
    updateDraft: lifecycle.updateDraft,
  };
}
