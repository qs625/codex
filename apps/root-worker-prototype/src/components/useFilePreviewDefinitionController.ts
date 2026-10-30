import { useEffect, useLayoutEffect, useState } from "react";
import type * as Monaco from "monaco-editor";

import type { FileLocation, FilePreview } from "../types";

type PreviewDefinitionPositionEditor = {
  getModel(): {
    getWordAtPosition(position: PreviewDefinitionPosition): {
      startColumn: number;
      endColumn: number;
    } | null;
  } | null;
};

type PreviewDefinitionPosition = {
  lineNumber: number;
  column: number;
};

type DefinitionEditor = Monaco.editor.IStandaloneCodeEditor;
type DefinitionDecorations = Monaco.editor.IEditorDecorationsCollection;

type DefinitionConfiguration = {
  editMode: "readonly" | "editing" | "saving";
  onNavigateToSymbol: (
    destination: FileLocation,
    sourceLocation: FileLocation,
  ) => void;
  preview: FilePreview | null;
};

export function resolvePreviewDefinitionPosition(
  editor: PreviewDefinitionPositionEditor,
  position: PreviewDefinitionPosition,
) {
  const word = editor.getModel()?.getWordAtPosition(position);
  if (!word) {
    return position;
  }

  return {
    lineNumber: position.lineNumber,
    column: Math.min(
      Math.max(position.column, word.startColumn),
      Math.max(word.startColumn, word.endColumn - 1),
    ),
  };
}

export function updateFilePreviewLinkDecoration(
  editor: DefinitionEditor | null,
  decorations: DefinitionDecorations | null,
  options: {
    enabled: boolean;
    modifierPressed: boolean;
    position: Monaco.Position | null;
  },
) {
  const domNode = editor?.getDomNode();
  const model = editor?.getModel();
  if (
    !editor ||
    !decorations ||
    !domNode ||
    !model ||
    !options.enabled ||
    !options.modifierPressed ||
    !options.position
  ) {
    domNode?.classList.remove("preview-editor-link-mode");
    decorations?.set([]);
    return;
  }

  const word = model.getWordAtPosition(options.position);
  if (!word) {
    domNode.classList.remove("preview-editor-link-mode");
    decorations.set([]);
    return;
  }

  domNode.classList.add("preview-editor-link-mode");
  decorations.set([
    {
      range: {
        startLineNumber: options.position.lineNumber,
        startColumn: word.startColumn,
        endLineNumber: options.position.lineNumber,
        endColumn: word.endColumn,
      },
      options: {
        inlineClassName: "preview-symbol-link",
      },
    },
  ]);
}

export function createFilePreviewDefinitionLifecycle({
  lspDefinition,
  logError,
}: {
  lspDefinition: Window["codexDesktop"]["lspDefinition"];
  logError: (message: string, error: unknown) => void;
}) {
  let configuration: DefinitionConfiguration | null = null;
  let editor: DefinitionEditor | null = null;
  let decorations: DefinitionDecorations | null = null;
  let editorDisposables: Monaco.IDisposable[] = [];
  let hoverPosition: Monaco.Position | null = null;
  let modifierPressed = false;
  let pendingDefinition = false;
  let enabled = false;

  function clearBinding(
    targetEditor: DefinitionEditor | null,
    targetDecorations: DefinitionDecorations | null,
  ) {
    targetDecorations?.clear();
    targetEditor?.getDomNode()?.classList.remove("preview-editor-link-mode");
  }

  function redraw(
    targetEditor: DefinitionEditor | null = editor,
    targetDecorations: DefinitionDecorations | null = decorations,
  ) {
    updateFilePreviewLinkDecoration(targetEditor, targetDecorations, {
      enabled,
      modifierPressed,
      position: hoverPosition,
    });
  }

  function configure(nextConfiguration: DefinitionConfiguration) {
    configuration = nextConfiguration;
    enabled =
      Boolean(nextConfiguration.preview?.lsp.enabled) &&
      nextConfiguration.editMode === "readonly";
    redraw();
  }

  function revealLocation() {
    if (!editor) {
      return;
    }
    const position = {
      lineNumber: configuration?.preview?.line ?? 1,
      column: configuration?.preview?.column ?? 1,
    };
    editor.revealPositionInCenter(position);
    editor.setPosition(position);
  }

  function disposeEditorBinding() {
    for (const disposable of editorDisposables) {
      disposable.dispose();
    }
    editorDisposables = [];
    clearBinding(editor, decorations);
    editor = null;
    decorations = null;
    hoverPosition = null;
  }

  function bindEditor(nextEditor: DefinitionEditor) {
    disposeEditorBinding();
    editor = nextEditor;
    decorations = nextEditor.createDecorationsCollection();
    const requestEditor = nextEditor;
    const requestDecorations = decorations;

    editorDisposables = [
      nextEditor.onMouseMove((event) => {
        hoverPosition = event.target.position ?? null;
        modifierPressed =
          event.event.browserEvent.metaKey || event.event.browserEvent.ctrlKey;
        redraw(requestEditor, requestDecorations);
      }),
      nextEditor.onMouseLeave(() => {
        hoverPosition = null;
        redraw(requestEditor, requestDecorations);
      }),
      nextEditor.onMouseDown((event) => {
        const requestConfiguration = configuration;
        const position = event.target.position;
        if (
          !enabled ||
          !requestConfiguration?.preview ||
          !position ||
          event.event.browserEvent.button !== 0 ||
          !(
            event.event.browserEvent.metaKey || event.event.browserEvent.ctrlKey
          ) ||
          pendingDefinition
        ) {
          return;
        }

        pendingDefinition = true;
        event.event.preventDefault();
        event.event.stopPropagation();
        event.event.browserEvent.preventDefault();
        event.event.browserEvent.stopPropagation();
        const sourcePosition = resolvePreviewDefinitionPosition(
          requestEditor,
          position,
        );
        const previewPath = requestConfiguration.preview.path;
        const onNavigateToSymbol = requestConfiguration.onNavigateToSymbol;

        void lspDefinition({
          path: previewPath,
          line: sourcePosition.lineNumber,
          column: sourcePosition.column,
        })
          .then((response) => {
            const destination = response.locations[0];
            if (response.enabled && destination) {
              onNavigateToSymbol(destination, {
                path: previewPath,
                line: sourcePosition.lineNumber,
                column: sourcePosition.column,
              });
            }
          })
          .catch((error) => {
            logError("Failed to resolve definition", error);
          })
          .finally(() => {
            pendingDefinition = false;
            if (
              requestEditor === editor &&
              requestDecorations === decorations
            ) {
              redraw(requestEditor, requestDecorations);
              return;
            }
            clearBinding(requestEditor, requestDecorations);
            redraw();
          });
      }),
      nextEditor.onDidDispose(() => {
        if (editor === nextEditor) {
          disposeEditorBinding();
        }
      }),
    ];
    revealLocation();
    redraw();
  }

  function handleModifierKey(
    event: Pick<KeyboardEvent, "metaKey" | "ctrlKey">,
  ) {
    modifierPressed = event.metaKey || event.ctrlKey;
    redraw();
  }

  function clearModifierState() {
    modifierPressed = false;
    redraw();
  }

  function attachWindowListeners(
    target: Pick<Window, "addEventListener" | "removeEventListener">,
  ) {
    target.addEventListener("keydown", handleModifierKey);
    target.addEventListener("keyup", handleModifierKey);
    target.addEventListener("blur", clearModifierState);
    return () => {
      target.removeEventListener("keydown", handleModifierKey);
      target.removeEventListener("keyup", handleModifierKey);
      target.removeEventListener("blur", clearModifierState);
    };
  }

  function dispose() {
    disposeEditorBinding();
  }

  return {
    attachWindowListeners,
    bindEditor,
    configure,
    dispose,
    revealLocation,
  };
}

export function useFilePreviewDefinitionController(
  configuration: DefinitionConfiguration,
) {
  const [lifecycle] = useState(() =>
    createFilePreviewDefinitionLifecycle({
      lspDefinition: (...args) => window.codexDesktop.lspDefinition(...args),
      logError: (message, error) => console.error(message, error),
    }),
  );

  useLayoutEffect(() => {
    lifecycle.configure(configuration);
  }, [
    configuration.editMode,
    configuration.onNavigateToSymbol,
    configuration.preview,
    lifecycle,
  ]);

  useEffect(() => {
    lifecycle.revealLocation();
  }, [
    configuration.preview?.column,
    configuration.preview?.line,
    configuration.preview?.path,
    lifecycle,
  ]);

  useEffect(() => {
    const detach = lifecycle.attachWindowListeners(window);
    return detach;
  }, [lifecycle]);

  return {
    bindEditor: lifecycle.bindEditor,
  };
}
