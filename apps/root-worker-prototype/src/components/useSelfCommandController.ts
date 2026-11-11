import { useReducer } from "react";
import { useI18n } from "../i18n/react";
import "../i18n/catalogs/shell";

type SelfUiText = string | { messageKey: "desktopOnly" | "packagedOnly" | "selfUnavailable" };

import {
  normalizeSelfCommandText,
  type SelfCommandProject,
} from "./SelfCommandDialog";

export type SelfCommandState = {
  error: SelfUiText | null;
  isOpen: boolean;
  isSubmitting: boolean;
  project: SelfCommandProject | null;
  text: string;
  unavailableMessage: SelfUiText | null;
};

type SelfCommandAction =
  | { type: "close" }
  | { type: "loadFailed"; error: string }
  | { type: "open" }
  | { type: "projectLoaded"; project: SelfCommandProject }
  | { type: "projectUnavailable" }
  | { type: "setText"; text: string }
  | { type: "submitFailed"; error: SelfUiText }
  | { type: "submitFinished" }
  | { type: "submitStarted" }
  | { type: "submitSucceeded" }
  | { type: "unavailableInBrowser" };

type SelfCommandDesktopApi = {
  getSelfProject?: () => Promise<{ project: SelfCommandProject | null }>;
  startSelfCommand?: (payload: { text: string }) => Promise<{
    thread: unknown;
  }>;
};

export const INITIAL_SELF_COMMAND_STATE: SelfCommandState = {
  error: null,
  isOpen: false,
  isSubmitting: false,
  project: null,
  text: "",
  unavailableMessage: null,
};

export function reduceSelfCommandState(
  state: SelfCommandState,
  action: SelfCommandAction,
): SelfCommandState {
  switch (action.type) {
    case "open":
      return {
        ...state,
        error: null,
        isOpen: true,
        project: null,
        text: "",
        unavailableMessage: null,
      };
    case "close":
      return state.isSubmitting
        ? state
        : {
            ...state,
            error: null,
            isOpen: false,
            text: "",
          };
    case "setText":
      return { ...state, text: action.text };
    case "unavailableInBrowser":
      return {
        ...state,
        unavailableMessage: { messageKey: "desktopOnly" },
      };
    case "projectUnavailable":
      return {
        ...state,
        unavailableMessage: { messageKey: "packagedOnly" },
      };
    case "projectLoaded":
      return { ...state, project: action.project };
    case "loadFailed":
      return {
        ...state,
        error: action.error,
        unavailableMessage: { messageKey: "selfUnavailable" },
      };
    case "submitStarted":
      return { ...state, error: null, isSubmitting: true };
    case "submitSucceeded":
      return { ...state, isOpen: false, text: "" };
    case "submitFailed":
      return { ...state, error: action.error };
    case "submitFinished":
      return { ...state, isSubmitting: false };
  }
}

export async function loadSelfCommandProject({
  desktopApi,
  dispatch,
  formatError,
}: {
  desktopApi: SelfCommandDesktopApi | undefined;
  dispatch: (action: SelfCommandAction) => void;
  formatError: (error: unknown) => string;
}) {
  dispatch({ type: "open" });
  if (!desktopApi?.getSelfProject || !desktopApi.startSelfCommand) {
    dispatch({ type: "unavailableInBrowser" });
    return;
  }

  try {
    const payload = await desktopApi.getSelfProject();
    if (!payload.project) {
      dispatch({ type: "projectUnavailable" });
      return;
    }
    dispatch({ project: payload.project, type: "projectLoaded" });
  } catch (error) {
    dispatch({ error: formatError(error), type: "loadFailed" });
  }
}

export async function submitSelfCommand({
  desktopApi,
  dispatch,
  formatError,
  onThreadStarted,
  state,
}: {
  desktopApi: SelfCommandDesktopApi | undefined;
  dispatch: (action: SelfCommandAction) => void;
  formatError: (error: unknown) => string;
  onThreadStarted: (thread: unknown) => Promise<void> | void;
  state: SelfCommandState;
}) {
  const text = normalizeSelfCommandText(state.text);
  if (!state.project || !text || state.isSubmitting) {
    return;
  }
  if (!desktopApi?.startSelfCommand) {
    dispatch({
      error: { messageKey: "desktopOnly" },
      type: "submitFailed",
    });
    return;
  }

  dispatch({ type: "submitStarted" });
  try {
    const payload = await desktopApi.startSelfCommand({ text });
    await onThreadStarted(payload.thread);
    dispatch({ type: "submitSucceeded" });
  } catch (error) {
    dispatch({ error: formatError(error), type: "submitFailed" });
  } finally {
    dispatch({ type: "submitFinished" });
  }
}

export function useSelfCommandController({
  formatError,
  onThreadStarted,
}: {
  formatError: (error: unknown) => string;
  onThreadStarted: (thread: unknown) => Promise<void> | void;
}) {
  const { t } = useI18n("shell");
  const [state, dispatch] = useReducer(
    reduceSelfCommandState,
    INITIAL_SELF_COMMAND_STATE,
  );
  const desktopApi = (
    window as Window & { codexDesktop?: Window["codexDesktop"] }
  ).codexDesktop;

  return {
    ...state,
    error: typeof state.error === "object" && state.error ? t(state.error.messageKey) : state.error,
    unavailableMessage: typeof state.unavailableMessage === "object" && state.unavailableMessage
      ? t(state.unavailableMessage.messageKey) : state.unavailableMessage,
    close: () => dispatch({ type: "close" }),
    open: () =>
      loadSelfCommandProject({
        desktopApi,
        dispatch,
        formatError,
      }),
    setText: (text: string) => dispatch({ text, type: "setText" }),
    submit: () =>
      submitSelfCommand({
        desktopApi,
        dispatch,
        formatError,
        onThreadStarted,
        state,
      }),
  };
}
