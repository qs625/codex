import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useLocale } from "../i18n/react";

import { toErrorMessage } from "../lib/shared";
import {
  buildUserInputAnswers,
  normalizeUserInputRequest,
  type UserInputDraft,
} from "../lib/userInputRequests";
import type { PendingUserInputRequest } from "../types";

type HasPendingRequest = (threadId: string) => boolean;

type UserInputRequestState = Record<string, PendingUserInputRequest>;
type UserInputRequestStateUpdate = (
  current: UserInputRequestState,
) => UserInputRequestState;

export function selectUserInputRequests(
  requestsById: UserInputRequestState,
  selectedThreadId: string | null,
) {
  return Object.values(requestsById)
    .filter((request) => request.threadId === selectedThreadId)
    .sort((left, right) => left.requestId.localeCompare(right.requestId));
}

export function createUserInputRequestController({
  clearGlobalError,
  formatError,
  getRequests,
  reportGlobalError,
  respondUserInput,
  cancelUserInput,
  setRequests,
}: {
  clearGlobalError: () => void;
  formatError: (error: unknown) => string;
  getRequests: () => UserInputRequestState;
  reportGlobalError: (message: string) => void;
  respondUserInput: (request: {
    requestId: string;
    answers: Record<string, { answers: string[] }>;
  }) => Promise<unknown>;
  cancelUserInput: (request: { requestId: string }) => Promise<unknown>;
  setRequests: (update: UserInputRequestStateUpdate) => void;
}) {
  const hasPendingForThread: HasPendingRequest = (threadId) =>
    Object.values(getRequests()).some(
      (request) => request.threadId === threadId,
    );

  const handleRequest = (payload: unknown) => {
    const request = normalizeUserInputRequest(payload);
    if (!request) {
      return null;
    }
    setRequests((current) => ({
      ...current,
      [request.requestId]: request,
    }));
    return { threadId: request.threadId };
  };

  const handleResolved = (requestId: string) => {
    setRequests((current) => {
      if (!current[requestId]) {
        return current;
      }
      const next = { ...current };
      delete next[requestId];
      return next;
    });
  };

  const clearThread = (threadId: string) => {
    setRequests((current) => {
      const next = Object.fromEntries(
        Object.entries(current).filter(
          ([, request]) => request.threadId !== threadId,
        ),
      );
      return Object.keys(next).length === Object.keys(current).length
        ? current
        : next;
    });
  };

  const removeThreads = (threadIds: Iterable<string>) => {
    const threadIdSet = new Set(threadIds);
    setRequests((current) => {
      const next = Object.fromEntries(
        Object.entries(current).filter(
          ([, request]) => !threadIdSet.has(request.threadId),
        ),
      );
      return Object.keys(next).length === Object.keys(current).length
        ? current
        : next;
    });
  };

  const respond = async (
    request: PendingUserInputRequest,
    drafts: Record<string, UserInputDraft>,
  ) => {
    const requestId = request.requestId;
    setRequests((current) =>
      current[requestId]
        ? {
            ...current,
            [requestId]: {
              ...current[requestId],
              status: "submitting",
              error: null,
            },
          }
        : current,
    );
    clearGlobalError();
    try {
      await respondUserInput({
        requestId,
        answers: buildUserInputAnswers(request, drafts),
      });
      setRequests((current) => {
        if (!current[requestId]) {
          return current;
        }
        const next = { ...current };
        delete next[requestId];
        return next;
      });
    } catch (error) {
      setRequests((current) =>
        current[requestId]
          ? {
              ...current,
              [requestId]: {
                ...current[requestId],
                status: "failed",
                error: formatError(error),
              },
            }
          : current,
      );
    }
  };

  const cancel = async (request: PendingUserInputRequest) => {
    const requestId = request.requestId;
    setRequests((current) =>
      current[requestId]
        ? {
            ...current,
            [requestId]: {
              ...current[requestId],
              status: "submitting",
              error: null,
            },
          }
        : current,
    );
    clearGlobalError();
    try {
      await cancelUserInput({ requestId });
      setRequests((current) => {
        if (!current[requestId]) {
          return current;
        }
        const next = { ...current };
        delete next[requestId];
        return next;
      });
    } catch (error) {
      setRequests((current) =>
        current[requestId]
          ? {
              ...current,
              [requestId]: {
                ...current[requestId],
                status: "failed",
                error: formatError(error),
              },
            }
          : current,
      );
    }
  };

  return {
    cancel,
    clearThread,
    handleRequest,
    handleResolved,
    hasPendingForThread,
    removeThreads,
    respond,
  };
}

export function useUserInputRequestController({
  clearGlobalError,
  onRequestsCommitted,
  reportGlobalError,
  selectedThreadId,
}: {
  clearGlobalError: () => void;
  onRequestsCommitted: (hasPendingForThread: HasPendingRequest) => void;
  reportGlobalError: (message: string) => void;
  selectedThreadId: string | null;
}) {
  const { locale } = useLocale();
  const [requestsById, setRequestsById] = useState<UserInputRequestState>({});
  const requestsByIdRef = useRef<UserInputRequestState>({});
  const clearGlobalErrorRef = useRef(clearGlobalError);
  const onRequestsCommittedRef = useRef(onRequestsCommitted);
  const reportGlobalErrorRef = useRef(reportGlobalError);

  useLayoutEffect(() => {
    clearGlobalErrorRef.current = clearGlobalError;
    onRequestsCommittedRef.current = onRequestsCommitted;
    reportGlobalErrorRef.current = reportGlobalError;
  }, [clearGlobalError, onRequestsCommitted, reportGlobalError]);

  const [controller] = useState(() =>
    createUserInputRequestController({
      clearGlobalError: () => clearGlobalErrorRef.current(),
      formatError: toErrorMessage,
      getRequests: () => requestsByIdRef.current,
      reportGlobalError: (message) => reportGlobalErrorRef.current(message),
      respondUserInput: (request) =>
        window.codexDesktop.respondUserInputRequest(request),
      cancelUserInput: (request) =>
        window.codexDesktop.cancelUserInputRequest(request),
      setRequests: (update) => setRequestsById(update),
    }),
  );

  useEffect(() => {
    requestsByIdRef.current = requestsById;
    onRequestsCommittedRef.current(controller.hasPendingForThread);
  }, [controller, requestsById]);

  useEffect(() => {
    const unsubscribeRequest = window.codexDesktop.subscribeUserInputRequests(
      (payload) => {
        controller.handleRequest(payload);
      },
    );
    const unsubscribeResolved = window.codexDesktop.subscribeUserInputResolved(
      (payload) => {
        if (typeof payload?.requestId === "string") {
          controller.handleResolved(payload.requestId);
        }
      },
    );
    return () => {
      unsubscribeRequest();
      unsubscribeResolved();
    };
  }, [controller]);

  const selectedRequests = useMemo(
    () => selectUserInputRequests(requestsById, selectedThreadId),
    [requestsById, selectedThreadId, locale],
  );

  return {
    cancel: controller.cancel,
    clearThread: controller.clearThread,
    handleResolved: controller.handleResolved,
    hasPendingForThread: controller.hasPendingForThread,
    removeThreads: controller.removeThreads,
    respond: controller.respond,
    selectedRequests,
  };
}
