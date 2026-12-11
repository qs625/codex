import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useLocale } from "../i18n/react";

import {
  approvalRequestKey,
  buildApprovalResponse,
  normalizeApprovalRequest,
} from "../lib/approvalRequests";
import { toErrorMessage } from "../lib/shared";
import type {
  ApprovalDecision,
  ApprovalRequest,
  JsonRpcRequestId,
} from "../types";

type ServerRequest = {
  id: JsonRpcRequestId;
  method: string;
  params?: unknown;
};

type HasPendingApprovalRequest = (threadId: string) => boolean;

const MCP_ELICITATION_METHOD = "mcpServer/elicitation/request";

// Original request facts are local presentation input, never an RPC extension.
type ApprovalRequestState = Record<string, ApprovalRequest & { sourceRequest?: ServerRequest }>;
type ApprovalRequestStateUpdate = (
  current: ApprovalRequestState,
) => ApprovalRequestState;

export function selectApprovalRequests(
  requestsById: ApprovalRequestState,
  selectedThreadId: string | null,
) {
  return Object.values(requestsById)
    .filter((request) => request.threadId === selectedThreadId)
    .map((request) => {
      const projected = request.sourceRequest ? normalizeApprovalRequest(request.sourceRequest) : null;
      return projected ? { ...request, title: projected.title, detail: projected.detail, metadata: projected.metadata } : request;
    })
    .sort((left, right) => left.startedAtMs - right.startedAtMs);
}

export function createApprovalRequestController({
  clearGlobalError,
  formatError,
  getRequests,
  rejectServerRequest,
  reportGlobalError,
  respondServerRequest,
  setRequests,
}: {
  clearGlobalError: () => void;
  formatError: (error: unknown) => string;
  getRequests: () => ApprovalRequestState;
  rejectServerRequest: (request: {
    requestId: JsonRpcRequestId;
    message: string;
  }) => Promise<unknown>;
  reportGlobalError: (message: string) => void;
  respondServerRequest: (request: {
    requestId: JsonRpcRequestId;
    result: unknown;
  }) => Promise<unknown>;
  setRequests: (update: ApprovalRequestStateUpdate) => void;
}) {
  const hasPendingForThread: HasPendingApprovalRequest = (threadId) =>
    Object.values(getRequests()).some(
      (request) => request.threadId === threadId,
    );

  const handleServerRequest = (request: ServerRequest) => {
    const approvalRequest = normalizeApprovalRequest(request);
    if (!approvalRequest) {
      // Elicitations we cannot render (form-mode prompts) are declined
      // quietly, matching the previous behavior instead of surfacing an
      // "unsupported request" error for a server-initiated prompt.
      if (request.method === MCP_ELICITATION_METHOD) {
        void respondServerRequest({
          requestId: request.id,
          result: { action: "decline" },
        }).catch((error) => {
          reportGlobalError(formatError(error));
        });
        return null;
      }
      const message = `Unsupported app-server request: ${request.method}`;
      reportGlobalError(message);
      void rejectServerRequest({
        requestId: request.id,
        message,
      }).catch((error) => {
        reportGlobalError(formatError(error));
      });
      return null;
    }
    setRequests((current) => ({
      ...current,
      [approvalRequestKey(approvalRequest.requestId)]: { ...approvalRequest, sourceRequest: request },
    }));
    return { threadId: approvalRequest.threadId };
  };

  const handleResolved = (
    threadId: string,
    requestId: JsonRpcRequestId,
  ) => {
    setRequests((current) => {
      const key = approvalRequestKey(requestId);
      if (current[key]?.threadId !== threadId) {
        return current;
      }
      const next = { ...current };
      delete next[key];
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
    request: ApprovalRequest,
    decision: ApprovalDecision,
  ) => {
    const key = approvalRequestKey(request.requestId);
    setRequests((current) =>
      current[key]
        ? {
            ...current,
            [key]: {
              ...current[key],
              status: "submitting",
              error: null,
            },
          }
        : current,
    );
    clearGlobalError();
    try {
      await respondServerRequest({
        requestId: request.requestId,
        result: buildApprovalResponse(request, decision),
      });
      setRequests((current) => {
        if (!current[key]) {
          return current;
        }
        const next = { ...current };
        delete next[key];
        return next;
      });
    } catch (error) {
      setRequests((current) =>
        current[key]
          ? {
              ...current,
              [key]: {
                ...current[key],
                status: "failed",
                error: formatError(error),
              },
            }
          : current,
      );
    }
  };

  return {
    clearThread,
    handleResolved,
    handleServerRequest,
    hasPendingForThread,
    removeThreads,
    respond,
  };
}

export function useApprovalRequestController({
  clearGlobalError,
  onRequestsCommitted,
  reportGlobalError,
  selectedThreadId,
}: {
  clearGlobalError: () => void;
  onRequestsCommitted: (
    hasPendingForThread: HasPendingApprovalRequest,
  ) => void;
  reportGlobalError: (message: string) => void;
  selectedThreadId: string | null;
}) {
  const { locale } = useLocale();
  const [requestsById, setRequestsById] = useState<ApprovalRequestState>({});
  const requestsByIdRef = useRef<ApprovalRequestState>({});
  const clearGlobalErrorRef = useRef(clearGlobalError);
  const onRequestsCommittedRef = useRef(onRequestsCommitted);
  const reportGlobalErrorRef = useRef(reportGlobalError);

  useLayoutEffect(() => {
    clearGlobalErrorRef.current = clearGlobalError;
    onRequestsCommittedRef.current = onRequestsCommitted;
    reportGlobalErrorRef.current = reportGlobalError;
  }, [clearGlobalError, onRequestsCommitted, reportGlobalError]);

  const [controller] = useState(() =>
    createApprovalRequestController({
      clearGlobalError: () => clearGlobalErrorRef.current(),
      formatError: toErrorMessage,
      getRequests: () => requestsByIdRef.current,
      rejectServerRequest: (request) =>
        window.codexDesktop.rejectServerRequest(request),
      reportGlobalError: (message) =>
        reportGlobalErrorRef.current(message),
      respondServerRequest: (request) =>
        window.codexDesktop.respondServerRequest(request),
      setRequests: (update) => setRequestsById(update),
    }),
  );

  useEffect(() => {
    requestsByIdRef.current = requestsById;
    onRequestsCommittedRef.current(controller.hasPendingForThread);
  }, [controller, requestsById]);

  const selectedRequests = useMemo(
    () => selectApprovalRequests(requestsById, selectedThreadId),
    [requestsById, selectedThreadId, locale],
  );

  return {
    clearThread: controller.clearThread,
    handleResolved: controller.handleResolved,
    handleServerRequest: controller.handleServerRequest,
    hasPendingForThread: controller.hasPendingForThread,
    removeThreads: controller.removeThreads,
    respond: controller.respond,
    selectedRequests,
  };
}
