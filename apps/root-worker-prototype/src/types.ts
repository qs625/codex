import type { InitContextStructured as GeneratedInitContextStructured } from "../../../codex-rs/app-server-protocol/schema/typescript/InitContextStructured";
import type { UserInput } from "../../../codex-rs/app-server-protocol/schema/typescript/UserInput";

/// Persisted Agent Role facts. The role is now a durable thread fact written
/// by `update_role`: `name` and `description` are both optional, and legacy
/// rollouts may still carry `source`, which the UI ignores.
export type InitContextAgentRoleFact = {
  type: "agentRole";
  name?: string | null;
  description?: string | null;
  /** Legacy rollouts only; ignored. */
  source?: string | null;
};

/// Client view of the Init Context structured facts. The `agents` (Agent
/// types) variant is removed; legacy rollouts that still carry it are filtered
/// out by `withVisibleInitContextSections` and never reach this union.
export type InitContextStructured =
  | Exclude<GeneratedInitContextStructured, { type: "agentRole" } | { type: "agents" }>
  | InitContextAgentRoleFact;

type ConversationAnnotationUserInput = Extract<
  UserInput,
  { type: "conversationAnnotation" }
>;

export type ThreadOrigin =
  | "cli"
  | "vscode"
  | "exec"
  | "appServer"
  | "unknown"
  | { custom: string }
  | { subAgent: SubAgentSource };

type SubAgentSource =
  | "review"
  | "compact"
  | "memory_consolidation"
  | { other: string }
  | {
      thread_spawn: {
        parent_thread_id: string;
        depth: number;
        agent_path: string | null;
        agent_nickname: string | null;
        agent_role: string | null;
      };
    };

type ThreadItemTimestamps = {
  startedAtMs?: number | null;
  completedAtMs?: number | null;
  createdAtMs?: number | null;
};

export type InterAgentDisplayContentPart =
  | {
      type: "text";
      text: string;
    }
  | {
      type: "image_ref";
      attachmentId: string;
      imageUrl: string | null;
    };

export type ThreadItem = ThreadItemTimestamps &
  (
    | {
      type: "userMessage";
      id: string;
      modelInputProvenance?: {
        segments: Array<{
          sourceInputIndex: number;
          content: Array<
            | { type: "input_text"; text: string }
            | { type: "input_image"; image_url: string; detail?: string }
            | { type: "output_text"; text: string }
          >;
        }>;
      };
      content: Array<{
          type: string;
          text?: string;
          image_url?: string;
          name?: string;
          path?: string;
          text_elements?: unknown[];
          annotationSessionId?: string;
          browserTabId?: string;
          pageUrl?: string;
          pageTitle?: string;
          destinationThreadId?: string;
          source?: ConversationAnnotationUserInput["source"];
          requestId?: string;
          annotationId?: string;
          surface?: string;
          region?: string;
          tag?: string;
          role?: string | null;
          label?: string | null;
          textExcerpt?: string | null;
          ancestryHints?: string[];
          comment?: string;
          selections?: ConversationAnnotationUserInput["selections"];
        }>;
      }
    | {
        type: "agentMessage";
        id: string;
        text: string;
        phase: string | null;
        memoryCitation: unknown | null;
      }
    | {
        type: "injectedContext";
        id: string;
        kind?:
          | "initialization"
          | "compactionBoundary"
          | "initializationTools"
          | "compactionTools";
        injectionReason?: string;
        title: string;
        preview: string;
        sections: Array<{
          id?: string;
          kind?: string;
          channel?: string;
          placement?: string;
          order?: number;
          label: string;
          text: string;
          structured?: InitContextStructured;
        }>;
      }
    | {
        type: "plan";
        id: string;
        text: string;
      }
    | {
        type: "reasoning";
        id: string;
        summary: string[];
        content: string[];
      }
    | {
        type: "commandExecution";
        id: string;
        command: string;
        cwd: string;
        processId?: string | null;
        source?: string | null;
        status: string;
        notifyOn?: "output" | "exit" | string | null;
        aggregatedOutput: string | null;
        exitCode: number | null;
        durationMs: number | null;
      }
    | {
        type: "codeModeCellNotification";
        id: string;
        originTurnId: string;
        originCallId: string;
        cellId: string;
        status: "output" | "completed" | "failed" | "terminated";
        content: Array<
          | { type: "input_text" | "output_text"; text: string }
          | { type: "input_image"; image_url: string; detail?: string | null }
        >;
      }
    | {
        type: "commandExecutionNotification";
        id: string;
        commandItemId: string;
        kind: "output" | "exit" | string;
        message: string;
        output: string | null;
        exitCode: number | null;
        createdAtMs: number;
      }
    | {
        type: "commandWait";
        id: string;
        commandId: string;
        status: "running" | "completed" | string;
        notification: "output" | "exit" | string | null;
        exitCode: number | null;
        wallTimeSeconds: number;
        waitTimeoutMs: number;
        createdAtMs: number;
      }
    | {
        type: "commandWriteStdin";
        id: string;
        commandId: string;
        bytesWritten: number;
        containsNewline: boolean;
        createdAtMs: number;
      }
    | {
        type: "fileChange";
        id: string;
        changes: Array<{ path: string; kind: string; diff?: string; move_path?: string | null }>;
        status: string;
      }
    | {
        type: "collabAgentToolCall";
        id: string;
        tool: string;
        status: string;
        senderThreadId: string;
        senderPath: string;
        receiverThreadIds: string[];
        receiverPaths: string[];
        timeoutMs?: number | null;
        prompt: string | null;
        contentParts?: InterAgentDisplayContentPart[];
        model: string | null;
        reasoningEffort: string | null;
        agentsStates: Record<
          string,
          {
            path?: string | null;
            agentNickname?: string | null;
            agentRole?: string | null;
            lifecycleStatus: ThreadLifecycleStatus;
            message?: string | null;
          }
        >;
      }
    | {
        type: "collabAgentMessage";
        id: string;
        operation: string;
        senderThreadId: string | null;
        senderPath: string;
        recipientThreadId: string | null;
        recipientPath: string;
        otherRecipientPaths: string[];
        content: string;
        contentParts?: InterAgentDisplayContentPart[];
        triggerTurn: boolean;
      }
    | {
        type: "clientRecovery";
        id: string;
        activationId: string;
        releaseId: string;
        reason: string;
        occurredAt: string;
        fallbackReleaseId?: string | null;
      }
    | {
        type: "modelStreamRecovery";
        id: string;
        committedItemCount: number;
        reason: "streamDisconnected" | "responseCompletedBeforeItemDone";
        occurredAtMs: number;
      }
    | {
        type: "collabAgentStatusUpdate";
        id: string;
        senderThreadId: string | null;
        senderPath: string;
        recipientThreadId: string | null;
        recipientPath: string;
        lifecycleStatus: {
          path?: string | null;
          agentNickname?: string | null;
          agentRole?: string | null;
          lifecycleStatus: ThreadLifecycleStatus;
          message?: string | null;
        };
      }
    | {
        type: "dynamicToolCall";
        id: string;
        namespace: string | null;
        tool: string;
        arguments: unknown;
        status: string;
        contentItems: unknown[] | null;
        success: boolean | null;
        durationMs: number | null;
      }
    | {
        type: "builtinToolCall";
        id: string;
        tool: string;
        arguments: unknown;
        status: string;
        output: unknown | null;
      }
    | {
        type: "eventDrivenToolCall";
        id: string;
        tool: string;
        arguments: unknown;
        status: string;
        output: unknown | null;
      }
    | {
        type: "eventDrivenTool";
        id: string;
        tool: string;
        title: string;
        text: string;
      }
    | {
        type: "eventCommandCall";
        id: string;
        subscriptionId: string;
        command: string;
        cwd: string | null;
        label: string | null;
        status: string;
        output: unknown | null;
      }
    | {
        type: "eventCommandEvent";
        id: string;
        subscriptionId: string;
        kind: string;
        label: string | null;
        command: string;
        cwd: string | null;
        line: string | null;
        sequence: number | null;
        exitCode: number | null;
        signal: string | null;
        message: string | null;
        truncated: boolean;
        createdAt: number;
      }
    | {
        type: "workflowRunProgress";
        id: string;
        event: ThreadWorkflowRunProgressEvent;
      }
    | {
        type: "mcpToolCall";
        id: string;
        server: string;
        tool: string;
        status: string;
        arguments: unknown;
        result: unknown | null;
        error: unknown | null;
        durationMs: number | null;
      }
    | {
        type: "mcpInput";
        id: string;
        serverName: string;
        source?: {
          kind: "client" | "agent" | "event" | "external_app";
          label?: string;
        };
        text?: string;
        attachments?: Array<{
          kind?: string;
          mime?: string;
          name?: string;
          path?: string;
          dataUrl?: string;
          size?: number;
        }>;
        content: unknown;
      }
    | {
        type: "webSearch";
        id: string;
        query: string;
        action: string | null;
      }
    | {
        type: "enteredReviewMode" | "exitedReviewMode";
        id: string;
        review: string;
      }
    | {
        type: "imageView";
        id: string;
        path: string | null;
      }
    | {
        type: "imageGeneration";
        id: string;
        status: string | null;
        arguments: unknown;
        revisedPrompt: string | null;
        result: string | null;
        savedPath: string | null;
        imageUrl?: string | null;
      }
    | {
        type: "threadGoalUpdate";
        id: string;
        goal: ThreadGoal;
        action: ThreadGoalUpdateAction;
        source: ThreadGoalUpdateSource;
        previousStatus: ThreadGoalStatus | null;
      }
    | {
        type: "contextCompaction";
        id: string;
        summary?: string | null;
      }
  );

export type ConversationArtifactSource =
  | {
      type: "inline";
      content: string;
      mimeType: string;
      language?: string | null;
      truncated?: boolean;
    }
  | {
      type: "url";
      url: string;
      mimeType?: string | null;
      fallbackContent?: string | null;
    };

export type Turn = {
  id: string;
  items: ThreadItem[];
  itemsView: string;
  status: string;
  error: { message?: string } | null;
  startedAt: number | null;
  completedAt: number | null;
  durationMs: number | null;
};

type ThreadSkillKind = "explicit" | "implicit" | "all";

export type ThreadSkill = {
  name: string;
  path: string;
  kind: ThreadSkillKind;
};

type WorkflowSource = "home" | "project";

type WorkflowInputSpec = {
  type: string;
  description?: string | null;
};

export type WorkflowSummary = {
  id: string;
  name: string;
  description: string;
  source: WorkflowSource;
  path: string;
  entry: string;
  version?: string | null;
  whenToUse: string[];
  inputs: Record<string, WorkflowInputSpec>;
};

export type ThreadWorkflowRunProgressKind =
  | "started"
  | "resumed"
  | "completed"
  | "failed"
  | "aborted";

export type ThreadWorkflowRunProgressEvent = {
  runId: string;
  workflowId: string;
  status: unknown;
  runnerStatus: string;
  kind: ThreadWorkflowRunProgressKind;
  message: string;
  updatedAt: number;
};

type ThreadContextUsageCategoryBreakdown = {
  compact: number;
  skillsMetadata: number;
  concreteSkills: number;
  toolsMetadata: number;
  toolCalls: number;
  userMessages: number;
  llmMessages: number;
  reasoning: number;
};

type ThreadContextUsageSkill = {
  name: string;
  path: string;
  kind: ThreadSkillKind;
  loadCount: number;
};

type ThreadContextUsageToolBucket = {
  input: number;
  output: number;
};

type ThreadContextUsageToolBreakdown = {
  applyPatch: ThreadContextUsageToolBucket;
  fileOperations: ThreadContextUsageToolBucket;
  commands: ThreadContextUsageToolBucket;
  interAgent: ThreadContextUsageToolBucket;
  searchMedia: ThreadContextUsageToolBucket;
  otherTools: ThreadContextUsageToolBucket;
};

export type ThreadContextUsage = {
  budgetTokens?: number | null;
  budgetContextWindow?: number | null;
  compactTriggerTokens?: number | null;
  reasoningBytesKnown?: boolean;
  toolsMetadataSource?: "registeredTools";
  totalBytes: number;
  budgetUsedPercent: number | null;
  categories: ThreadContextUsageCategoryBreakdown;
  loadedSkills: {
    loadedCount: number;
    totalCount: number | null;
    skills: ThreadContextUsageSkill[];
  };
  toolBreakdown?: ThreadContextUsageToolBreakdown;
};

type TokenUsageBreakdown = {
  totalTokens: number;
  inputTokens: number;
  cachedInputTokens: number;
  outputTokens: number;
  reasoningOutputTokens: number;
};

export type ThreadTokenUsage = {
  total: TokenUsageBreakdown;
  last: TokenUsageBreakdown;
  modelContextWindow: number | null;
};

export type ThreadUsage = {
  tokenUsage: ThreadTokenUsage | null;
  contextUsage: ThreadContextUsage | null;
};

export type CacheUsageSnapshot = {
  epochId: string;
  reportedRequests: string;
  endedRequests: string | null;
  reportedUsage?: { inputTokens: string; cachedInputTokens: string };
  generation?: GenerationUsageSnapshot;
  result:
    | { status: "empty" }
    | { status: "known"; inputTokens: string; cachedInputTokens: string }
    | { status: "not_applicable" }
    | { status: "unknown"; reason: "legacy" | "missing_usage" | "unproven_transport" | "unclosed_scope" }
    | { status: "unavailable"; reason: "invalid_counts" | "overflow" };
};

export type GenerationUsageSnapshot = {
  generationRate?: {
    completedAttempts: string;
    samples: string;
    outputTokens: string;
    totalMicros: string;
    unavailable: boolean;
  };
  completedAttempts: string;
  ttftSamples: string;
  ttftTotalMicros: string;
  outputSamples: string;
  outputTokens: string;
  outputTotalMicros: string;
  incomplete: boolean;
  unknownHistory: boolean;
  ttftUnavailable: boolean;
  outputUnavailable: boolean;
  pending: boolean;
};

type ThreadStats = {
  compactionCount: number;
};

export type ThreadLifecycleActiveFlag =
  | "running"
  | "waitingOnApproval";

type ThreadLifecycleWaitReason =
  | "child"
  | "command"
  | "eventSubscription"
  | "retrying";

type ThreadLifecycleFinalStatus =
  | { type: "completed"; lastAgentMessage?: string | null }
  | { type: "errored"; message?: string | null }
  | { type: "cancelled" }
  | { type: "interrupted" }
  | { type: "shutdown" };

export type ThreadLifecycleStatus =
  | { type: "initializing" }
  | { type: "waiting"; reason: ThreadLifecycleWaitReason }
  | { type: "final"; result: ThreadLifecycleFinalStatus }
  | { type: "systemError"; message?: string | null }
  | {
      type: "active";
      activeFlags: ThreadLifecycleActiveFlag[];
    };

export type JsonRpcRequestId = string | number;

type ApprovalRequestKind =
  | "commandExecution"
  | "fileChange"
  | "permissions"
  | "urlElicitation";

export type ApprovalDecision =
  | "accept"
  | "acceptForSession"
  | "decline"
  | "cancel";

export type ApprovalRequest = {
  requestId: JsonRpcRequestId;
  kind: ApprovalRequestKind;
  threadId: string;
  turnId: string;
  itemId: string;
  startedAtMs: number;
  reason: string | null;
  title: string;
  detail: string;
  metadata: Array<{ label: string; value: string }>;
  permissions?: unknown;
  /** URL elicitations only: the external page the user must open. */
  url?: string;
  /** URL elicitations only: MCP server correlation id for the elicitation. */
  elicitationId?: string;
  status: "pending" | "submitting" | "failed";
  error: string | null;
  availableDecisions: ApprovalDecision[];
};

export type UserInputOption = {
  label: string;
  description: string;
};

export type UserInputQuestion = {
  id: string;
  header: string;
  question: string;
  options: UserInputOption[];
  isOther: boolean;
  isSecret: boolean;
};

export type UserInputRequestEvent = {
  requestId: string;
  threadId: string;
  questions: UserInputQuestion[];
};

export type PendingUserInputRequest = {
  requestId: string;
  threadId: string;
  questions: UserInputQuestion[];
  status: "pending" | "submitting" | "failed";
  error: string | null;
};

export type ThreadGoalStatus =
  | "active"
  | "paused"
  | "budgetLimited"
  | "complete";

type ThreadGoalUpdateAction =
  | "created"
  | "updated"
  | "paused"
  | "resumed"
  | "budgetLimited"
  | "completed";

type ThreadGoalUpdateSource = "modelTool" | "client" | "system";

export type ThreadGoal = {
  threadId: string;
  objective: string;
  status: ThreadGoalStatus;
  tokenBudget: number | null;
  tokensUsed: number;
  timeUsedSeconds: number;
  createdAt: number;
  updatedAt: number;
};

/** Renderer thread view, including runtime run-config overlays, not the raw wire DTO. */
export type Thread = {
  /** Canonical Morpheus thread identity. Legacy payloads may only include id. */
  threadId?: string;
  id: string;
  /** Runtime attachment/tree id kept for legacy sessionId compatibility. */
  runtimeSessionId?: string;
  sessionId: string;
  forkedFromId: string | null;
  preview: string;
  ephemeral: boolean;
  /** Runtime selection may be provider-neutral; persisted thread identity remains non-null. */
  modelProvider: string | null;
  model: string | null;
  reasoningEffort: string | null;
  serviceTier?: string | null;
  createdAt: number;
  updatedAt: number;
  lifecycleStatus: ThreadLifecycleStatus;
  path: string | null;
  cwd: string;
  cliVersion: string;
  source: ThreadOrigin;
  threadSource: string | null;
  agentNickname: string | null;
  agentRole: string | null;
  /**
   * One-line description of the thread's durable agent role, when present.
   */
  roleDescription?: string | null;
  /**
   * Client-owned agent identity, attached by the main process from
   * `inter-agents.sqlite`. app-server no longer sends `agentPath`; this field
   * is the desktop client's authoritative path for the thread.
   */
  agentPath?: string | null;
  /**
   * Client-owned parent thread id from `inter-agents.sqlite` (roots: null).
   * Server spawn parentage is gone, so this is the only parent source.
   */
  agentParentThreadId?: string | null;
  gitInfo: unknown | null;
  name: string | null;
  skills: ThreadSkill[];
  threadUsage?: ThreadUsage | null;
  tokenUsage?: ThreadTokenUsage | null;
  contextUsage?: ThreadContextUsage | null;
  cacheUsage?: CacheUsageSnapshot | null;
  stats?: ThreadStats | null;
  turns: Turn[];
  activeSubscriptionItems?: ThreadItem[];
  activeCommandItems?: ThreadItem[];
  effectiveInitContext?: {
    id: string;
    effectiveFromTurnId: string;
  } | null;
  /**
   * Live-only projection of user input still waiting for the next turn.
   * Absent for cold threads and after a runtime restart; never durable.
   */
  pendingInput?: ThreadPendingInput | null;
};

export type ThreadPendingInputItem = {
  id: string;
  /** Backend-truncated single-line preview; render verbatim, never re-truncate. */
  preview: string;
  queuedAtMs: number;
};

export type ThreadPendingInput = {
  count: number;
  items: ThreadPendingInputItem[];
};

export type BootstrapResponse = {
  workspace: string;
  threads: Thread[];
  materializedSelfThreadId?: string | null;
  selfProjectThreadId?: string | null;
  autoResume?: {
    resumedThreadIds: string[];
    skippedThreadIds: string[];
    failedThreadIds: string[];
    focusThreadId: string | null;
    errors: Array<{ threadId: string; message: string }>;
  };
  appServer: {
    connected: boolean;
    pid: number | null;
  };
};

type RunReasoningEffortOption = {
  reasoningEffort: string;
  description: string;
};

type RunModelServiceTier = {
  id: string;
  name: string;
  description: string;
};

export type RunModel = {
  id: string;
  model: string;
  modelProvider?: string | null;
  configured?: boolean;
  current?: boolean;
  displayName: string;
  description: string;
  hidden: boolean;
  supportedReasoningEfforts: RunReasoningEffortOption[];
  defaultReasoningEffort: string;
  contextWindow?: number | null;
  serviceTiers?: RunModelServiceTier[];
  isDefault: boolean;
};

export type RunModelListResponse = {
  data: RunModel[];
};

type ThreadProviderModelSelectionMode = "catalog" | "providerDefault" | "none";

export type ThreadProviderDescriptor = {
  id: string;
  displayName: string;
  kind: "native";
  description: string;
  modelSelection: {
    mode: ThreadProviderModelSelectionMode;
    modelProviders: string[];
  };
  capabilities: {
    startThread: boolean;
    sendInput: boolean;
    closeThread: boolean;
    listChildren: boolean;
    restoreThread: boolean;
    restoreSnapshot: boolean;
    eventStream: boolean;
    spawnChild: boolean;
    compact: boolean;
    workflow: boolean;
    pollEvent: boolean;
    commandSession: boolean;
    permissions: boolean;
    dynamicTools: boolean;
  };
};

export type ThreadProviderListResponse = {
  data: ThreadProviderDescriptor[];
};

export type NotificationEnvelope = {
  type: "notification" | "request" | "status" | "ready";
  notification?: {
    method: string;
    params?: unknown;
  };
  request?: {
    id: JsonRpcRequestId;
    method: string;
    params?: unknown;
  };
  status?: {
    connected: boolean;
    pid?: number | null;
    reason?: string;
    /** Host is recovering the owned app-server child after an unexpected exit. */
    restarting?: boolean;
    /** The most recent recovery attempt succeeded and the backend is usable. */
    recovered?: boolean;
    /** Typed facts about the last app-server exit, for supervision diagnostics. */
    lastExit?: {
      code?: number | null;
      signal?: string | null;
      pid?: number | null;
      at?: number;
      expected?: boolean;
      reason?: string | null;
    } | null;
    relaunch?: {
      ok: boolean;
      relaunching: boolean;
      alreadyRequested?: boolean;
      busy?: boolean;
      conflict?: boolean;
      reason?: string | null;
    };
    lifecycle?: {
      type: "rendererReload";
      phase:
        | "received"
        | "executing"
        | "shuttingDownAppServer"
        | "exiting"
        | "reloading"
        | "reloaded"
        | "fullRelaunchFallback"
        | "completed"
        | "failed";
      requestId?: string;
      activationId?: string | null;
      releaseId?: string | null;
      reason?: string | null;
    };
    runtimeSupervision?: {
      kind:
        | "unobserved"
        | "legacy_takeover_complete"
        | "direct_payload_observed_exited"
        | "degraded";
      reason?: string | null;
      observedAt?: string | null;
      generation?: {
        releaseId?: string | null;
        launchInstanceId?: string | null;
        payload?: {
          pid?: number | null;
          startIdentity?: number | null;
        } | null;
        processGroup?: {
          pgid?: number | null;
        } | null;
      } | null;
      observedIdentities?: Array<{
        pid?: number | null;
        startIdentity?: number | null;
      }>;
      observedProcesses?: Array<{
        identity?: {
          pid?: number | null;
          startIdentity?: number | null;
        } | null;
        parentPid?: number | null;
        pgid?: number | null;
        executable?: string | null;
      }>;
      warnings?: Array<{
        code?: string | null;
        message?: string | null;
        identity?: {
          pid?: number | null;
          startIdentity?: number | null;
        } | null;
        executable?: string | null;
        releaseId?: string | null;
        firstObservedAt?: string | null;
        lastAttemptedAt?: string | null;
        attemptCount?: number | null;
      }>;
    };
  };
};

export type AppServerErrorNotification = {
  threadId: string;
  turnId: string;
  willRetry: boolean;
  error: {
    message?: string;
    additionalDetails?: string | null;
  } | null;
};

/// Typed projection of an upcoming automatic retry, forwarded from
/// `retry/attempt`. Drives the retry status card; never inferred client-side.
export type AppServerRetryAttemptNotification = {
  threadId: string;
  turnId: string;
  /** `request` = transport retry before the stream started; `stream` = retry after it started. Absent means `stream`. */
  scope?: "request" | "stream";
  attempt: number;
  delayMs: number;
  nextAttemptAtMs: number;
  source: "backoff" | "retryAfter";
  baseDelayMs: number;
  maxDelayMs: number;
  retryAfterMs?: number | null;
  limit?: number | null;
};

export type TreeNode = {
  key: string;
  label: string;
  path: string;
  thread: Thread | null;
  threadId: string;
  isPlaceholder: boolean;
  descendantCount: number;
  children: TreeNode[];
};

export type SidebarTab = "local" | "cloud";

export type LocalAgentSidebar = {
  /** Parentless local root agents (projects/subagents), ordered for display under the virtual root. */
  roots: TreeNode[];
  /**
   * Chat conversations (no project cwd / chat-compat cwd), kept apart from the
   * agent tree and ordered by most recently updated.
   */
  chats: TreeNode[];
};

export type NewThreadDraft = {
  mode: "project" | "chat";
  projectPath: string;
  taskName: string;
  threadProvider: string | null;
  model: string | null;
  modelProvider: string | null;
  reasoningEffort: string | null;
  serviceTier: string | null;
};

export type TaskFilter = "all" | "todo" | "doing" | "blocked" | "done";

export type TodoCardItem = {
  id: string;
  title: string;
  ownerPath: string;
  status: Exclude<TaskFilter, "all">;
  statusLabel: string;
  updatedLabel: string;
  summary: string;
  threadId: string;
};

/// Compact facts for the message a Lark inbound message quotes. Mirrors the
/// `quoted` object the lark server merges into the structured `text` envelope:
/// `{ message_id, sender_name, msg_type, create_time, content }`. Every field
/// is nullable because the server emits `null` for facts it could not resolve.
export type LarkQuotedMessage = {
  messageId: string | null;
  senderName: string | null;
  msgType: string | null;
  createTime: string | null;
  content: string | null;
};

export type ConversationEntry = {
  fileChange?: Extract<ThreadItem, { type: "fileChange" }>;
  id: string;
  turnId?: string;
  kind: "message" | "event" | "tool" | "artifact" | "compact" | "context" | "mcpInput";
  author: string;
  role: "user" | "agent" | "system";
  text: string;
  timestamp: string;
  attachments: Array<{
    kind: "image" | "file";
    label: string;
    url?: string;
    path?: string;
  }>;
  annotation?: ConversationAnnotationUserInput;
  structuredUserInput?: Extract<
    ThreadItem,
    { type: "userMessage" }
  >["content"][number];
  modelInputContent?: Array<
    | { type: "input_text"; text: string }
    | { type: "input_image"; image_url: string; detail?: string }
    | { type: "output_text"; text: string }
  > | null;
  toolName?: string;
  toolStatus?: string;
  toolDurationMs?: number | null;
  toolDetails?: string;
  toolDetailsFactory?: () => string;
  toolDetailsDeferred?: boolean;
  initializationToolsJson?: string;
  toolOutput?: {
    label: string;
    text: string;
    isEmpty?: boolean;
    terminalEmulated?: boolean;
  };
  pollEventProgress?: {
    startedAtMs: number;
    currentTimeoutMs: number;
  };
  inputFact?: {
    kind: "command" | "subscription";
    title: string;
    detail?: string | null;
    status: "completed" | "failed" | "received";
    inspectItemId?: string | null;
  };
  interAgent?: {
    kind: "followup" | "spawn" | "incoming" | "status" | "completion";
    direction: "outgoing" | "incoming" | "event";
    senderPath?: string | null;
    agentThreadId?: string | null;
    targetPaths: string[];
    primaryPath: string;
    title: string;
    body?: string | null;
    contentParts?: InterAgentDisplayContentPart[];
    status?: string | null;
    chips?: string[];
  };
  artifact?: {
    title: string;
    source: ConversationArtifactSource;
    mimeType: string;
    content: string;
    language?: string | null;
    truncated?: boolean;
  };
  toolCategory?:
    | "system"
    | "command"
    | "commandNotification"
    | "eventDrivenSubscription"
    | "eventDrivenEvent"
    | "multiAgent"
    | "childCompletion"
    | "subagentNotification"
    | "workflow"
    | "goal"
    | "external"
    | "context";
  compactSummary?: string | null;
  injectedContext?: {
    kind?: Extract<ThreadItem, { type: "injectedContext" }>["kind"];
    injectionReason?: string;
    title: string;
    preview: string;
    sections: Extract<
      ThreadItem,
      { type: "injectedContext" }
    >["sections"];
  };
  mcpInput?: {
    serverName: string;
    source?: Extract<ThreadItem, { type: "mcpInput" }>["source"];
    /// Facts parsed from a Lark structured `text` envelope. Present only when
    /// the inbound `text` is the `source: "lark"` JSON the server emits; the
    /// body itself stays in `entry.text`. Used for source chips and `data-*`
    /// audit attributes, never for reply routing.
    lark?: {
      chatId: string | null;
      chatType: "p2p" | "group" | null;
      threadId: string | null;
      senderType: string | null;
      /// The message this inbound message quotes (`envelope.quoted`), when the
      /// Lark server resolved one. Read-only context; never used for routing.
      quoted?: LarkQuotedMessage;
    };
  };
  replyCard?: {
    /// Owning thread id; never shown.
    threadId: string;
    /// ok + error.code drive the rendering branch; the message is shown as the
    /// human-readable reason but never parsed for behavior.
    status: "delivered" | "unsupported_content" | "unavailable" | "invalid" | "not_found";
    /// The inbound platform message id (Feishu/Lark); never shown in the UI.
    /// Empty for client cards.
    messageId: string;
    sourceLabel: string;
    quotedText?: string;
    replyInThread?: boolean;
    reason?: string;
  };
  /// Marks an agent message projected from a successful `reply` to a client
  /// input. This is the agent's explicit reply to the user, so it renders as a
  /// visible message row and never folds into the activity block. No inbound
  /// input id is shown.
  replyRow?: boolean;
};

export type ConversationCell = {
  id: string;
  kind:
    | "message"
    | "event"
    | "tool"
    | "artifact"
    | "compact"
    | "context"
    | "mcpInput"
    | "activityFold";
  entries: ConversationEntry[];
  /// Present on `activityFold` cells: the run of consecutive left-side activity
  /// cells collapsed into one outer fold block. `entries` mirrors the flattened
  /// child entries so search and focus keep working.
  activityFold?: {
    cells: ConversationCell[];
    inProgress: boolean;
  };
};

export type InjectedContextSelection = {
  threadId: string;
  itemId: string;
  sectionIndex: number | null;
};

export type TreeMenuState = {
  threadId: string;
  x: number;
  y: number;
};

export type ComposerFile = {
  id: string;
  name: string;
  byteSize: number;
  file: File;
  previewUrl?: string;
};

export type ComposerImage = {
  id: string;
  name: string;
  mimeType: string;
  byteSize: number;
  bytes: ArrayBuffer;
  previewUrl: string;
};

export type DraftSkill = {
  name: string;
  path: string;
};

export type RightPanelView =
  | "preview"
  | "skills"
  | "git"
  | "browser"
  | "terminal"
  | "context-inspector";

export type ProjectTaskStatus = "todo" | "doing" | "done";

export type ProjectTaskProgress = {
  seq: number;
  text: string;
  author: string | null;
  at: number;
};

export type ProjectTask = {
  id: string;
  title: string;
  description: string;
  status: ProjectTaskStatus;
  needsDecision: boolean;
  decisionPrompt: string | null;
  createdAt: number;
  updatedAt: number;
  progress: ProjectTaskProgress[];
};

export type ProjectTaskSnapshotResult =
  | {
      ok: true;
      version: number;
      projectPath: string;
      tasks: ProjectTask[];
    }
  | {
      ok: false;
      error: { code: string; message: string };
    };

export type ProjectTaskCreateResult =
  | {
      ok: true;
      version: number;
      replayed?: boolean;
      task: ProjectTask;
    }
  | {
      ok: false;
      error: { code: string; message: string };
    };

export type FilePanelView = "preview" | "tree";

type FilePreviewImage = {
  path: string;
  mimeType: string;
  name: string;
  byteSize: number;
};

type FilePreviewPdf = {
  path: string;
  mimeType: string;
  name: string;
  byteSize: number;
  url: string;
};

export type FilePreview = {
  path: string;
  displayPath: string;
  content: string;
  language: string;
  line: number | null;
  column: number | null;
  lsp: {
    enabled: boolean;
    languageId: string | null;
    lspStatus: {
      phase:
        | "plain"
        | "unavailable"
        | "starting"
        | "indexing"
        | "ready"
        | "error";
      detail: string | null;
    };
    serverLabel: string | null;
    workspaceRoot: string | null;
    reason: string | null;
  };
  image?: FilePreviewImage | null;
  pdf?: FilePreviewPdf | null;
  localDocument?: {
    handle: string;
    url: string;
  } | null;
};

export type FileLocation = {
  path: string;
  line: number | null;
  column: number | null;
};

export type FileTreeEntry = {
  path: string;
  name: string;
  kind: "file" | "directory";
};

export type JsonConfigValue =
  | null
  | boolean
  | number
  | string
  | JsonConfigValue[]
  | { [key: string]: JsonConfigValue | undefined };

type ConfigLayerSource =
  | { type: "mdm"; domain: string; key: string }
  | { type: "system"; file: string }
  | { type: "user"; file: string; profile: string | null }
  | { type: "project"; dotCodexFolder: string }
  | { type: "sessionFlags" }
  | { type: "legacyManagedConfigTomlFromFile"; file: string }
  | { type: "legacyManagedConfigTomlFromMdm" };

export type ConfigLayerMetadata = {
  name: ConfigLayerSource;
  version: string;
};

export type ConfigLayer = {
  name: ConfigLayerSource;
  version: string;
  config: JsonConfigValue;
  disabledReason: string | null;
};

export type ConfigReadResponse = {
  config: Record<string, JsonConfigValue | undefined>;
  origins: Record<string, ConfigLayerMetadata | undefined>;
  layers: ConfigLayer[] | null;
};

export type ConfigEdit = {
  keyPath: string;
  value: JsonConfigValue;
  mergeStrategy: "replace" | "upsert";
};

export type ConfigBatchWriteParams = {
  edits: ConfigEdit[];
  filePath?: string | null;
  expectedVersion?: string | null;
  reloadUserConfig?: boolean;
};

export type ConfigWriteResponse = {
  status: "ok" | "okOverridden";
  version: string;
  filePath: string;
  overriddenMetadata?: {
    message: string;
    overridingLayer: ConfigLayerMetadata;
    effectiveValue: JsonConfigValue;
  } | null;
};

export type ConfigWorkspaceScope = "user" | "thread";
export type ConfigWorkspaceContext = {
  threadId: string | null;
  cwd: string | null;
  cwdIdentity: string | null;
  filesystem: string | null;
  unavailableReason: string | null;
};
export type ConfigWorkspaceTarget = {
  path: string;
  version: string;
  exists: boolean;
  identity: string | null;
  readonlyReason: string | null;
};
export type ConfigWorkspaceProviderPatchField =
  | "id" | "name" | "baseUrl" | "wireApi" | "envKey"
  | "requestMaxRetries" | "requestRetryBaseDelayMs" | "requestRetryMaxDelayMs"
  | "streamMaxRetries" | "streamIdleTimeoutMs" | "apiKey";
export type ConfigWorkspaceProvider = {
  id: string;
  name: string | null;
  baseUrl: string | null;
  wireApi: string | null;
  envKey: string | null;
  requestMaxRetries?: number | null;
  requestRetryBaseDelayMs?: number | null;
  requestRetryMaxDelayMs?: number | null;
  streamMaxRetries?: number | null;
  streamIdleTimeoutMs?: number | null;
  origin: ConfigLayerMetadata | null;
  readonlyReason: string | null;
  editableFields?: ConfigWorkspaceProviderPatchField[];
};
export type ConfigWorkspaceModelSource = "configured" | "catalog" | "override";
export type ConfigWorkspaceModelOption = {
  index: number | null;
  model: string;
  provider: string;
  source?: ConfigWorkspaceModelSource | null;
  catalogContextWindow?: number | null;
  catalogMaxContextWindow?: number | null;
  contextWindow?: number | null;
  readonlyReason: string | null;
};
export type ConfigWorkspaceCatalogModelEdit = {
  provider: string;
  model: string;
  contextWindow?: number | null;
};
export type ConfigWorkspaceReadParams = {
  threadId: string | null;
  scope: ConfigWorkspaceScope;
};
export type ConfigWorkspaceReadResponse = {
  context: ConfigWorkspaceContext;
  target: ConfigWorkspaceTarget | null;
  values: Record<string, JsonConfigValue>;
  effectiveValues: Record<string, JsonConfigValue>;
  inheritedValues: Record<string, JsonConfigValue>;
  origins: Record<string, ConfigLayerMetadata>;
  providers: ConfigWorkspaceProvider[];
  modelOptions: ConfigWorkspaceModelOption[];
  compactPreview: {
    source: "inline" | "explicitFile" | "workspaceFile" | "userFile" | "builtIn";
    path: string | null;
    text: string | null;
  } | null;
  compactError: string | null;
  instructions: ConfigWorkspaceResources;
  skills: ConfigWorkspaceResources;
};
export type ConfigWorkspaceResources = {
  sources: Array<{ path: string; name: string; enabled: boolean }>;
  roots: string[];
  unavailableReason: string | null;
  omissions: string[];
};
export type ConfigWorkspaceProviderFields = {
  id: string;
  name: string;
  baseUrl: string;
  wireApi: string;
  envKey: string | null;
  requestMaxRetries?: number | null;
  requestRetryBaseDelayMs?: number | null;
  requestRetryMaxDelayMs?: number | null;
  streamMaxRetries?: number | null;
  streamIdleTimeoutMs?: number | null;
};
export type ConfigWorkspaceWriteParams = {
  scope: ConfigWorkspaceScope;
  context: ConfigWorkspaceContext;
  target: ConfigWorkspaceTarget;
  fields: Record<string, JsonConfigValue>;
  providers: Array<{
    originalId: string | null;
    value: ConfigWorkspaceProviderFields | null;
    patch?: Partial<Record<ConfigWorkspaceProviderPatchField, JsonConfigValue>>;
  }>;
  models: Array<{
    index: number | null;
    model: string;
    provider: string;
    remove: boolean;
  }>;
  catalogModels: ConfigWorkspaceCatalogModelEdit[];
};
export type ConfigWorkspaceWriteResult =
  | { ok: true; response: ConfigWriteResponse }
  | { ok: false; error: { code: string | null; message: string } };

export type Account =
  | { type: "apiKey" }
  | { type: "chatgpt"; email: string; planType: string }
  | { type: "amazonBedrock" };

// Mirrors the app-server protocol's `RefreshTokenFailedReason` enum
// (codex-rs/app-server-protocol/schema/typescript/RefreshTokenFailedReason.ts).
export type RefreshTokenFailedReason =
  | "expired"
  | "exhausted"
  | "revoked"
  | "other";

// Mirrors the app-server protocol's `AuthFailure`: a permanent credential
// failure that requires the user to sign in again. Only permanent refresh
// failures are projected here; transient/network errors never populate it.
export type AuthFailure = {
  reason: RefreshTokenFailedReason;
  message: string;
};

export type GetAccountResponse = {
  account: Account | null;
  requiresOpenaiAuth: boolean;
  // Omitted entirely when there is no permanent auth failure.
  authFailure?: AuthFailure | null;
};

export type LoginAccountResponse =
  | { type: "apiKey" }
  | { type: "chatgpt"; loginId: string; authUrl: string }
  | {
      type: "chatgptDeviceCode";
      loginId: string;
      verificationUrl: string;
      userCode: string;
    };

export type AccountLoginCompletedNotification = {
  loginId: string | null;
  success: boolean;
  error: string | null;
};
