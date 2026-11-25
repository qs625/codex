"use strict";

/**
 * Host-side supervision for the owned app-server child.
 *
 * `AppServerClient` only knows how to run one child process; it does not know
 * *why* a child exited. This module owns the recovery policy:
 *
 *   1. Ignore exits that are already accounted for (app quit, controlled
 *      runtime restart, Host-initiated stop).
 *   2. Otherwise restart the child with bounded attempts and exponential
 *      backoff. A restart only counts as recovered once initialize +
 *      client/lifecycle/register succeed (the restart promise owns that).
 *   3. When the budget is exhausted (or the exit is fatal), escalate to the
 *      Host exit path so the Launcher can rebuild the whole process tree.
 *
 * Escalation is deliberately *not* another restart: unbounded restarts would
 * hide a real crash loop instead of surfacing it.
 */

// Three attempts absorb a transient crash without masking a real loop: the
// total delay before escalation stays under ~6s, so a user-visible failure
// still arrives quickly.
const DEFAULT_MAX_ATTEMPTS = 3;
const DEFAULT_INITIAL_BACKOFF_MS = 500;
const DEFAULT_MAX_BACKOFF_MS = 5_000;
// A child that stays healthy this long has earned a fresh recovery budget;
// a fast crash loop never reaches it.
const DEFAULT_HEALTHY_UPTIME_MS = 60_000;

// Signals that indicate a native fault rather than a transient kill. Retrying
// these just reproduces the crash, so they escalate immediately.
const FATAL_SIGNALS = new Set([
  "SIGSEGV",
  "SIGBUS",
  "SIGILL",
  "SIGFPE",
  "SIGABRT",
]);

function classifyAppServerExit(facts = {}) {
  if (facts.expected === true) {
    return {
      kind: "expected",
      recoverable: false,
      reason: "exit was requested by the Host (quit, stop, or controlled restart)",
    };
  }
  const signal = typeof facts.signal === "string" ? facts.signal : null;
  if (signal && FATAL_SIGNALS.has(signal)) {
    return {
      kind: "fatal",
      recoverable: false,
      reason: `app-server died from a fatal signal (${signal})`,
    };
  }
  return {
    kind: "unexpected",
    recoverable: true,
    reason: "app-server exited unexpectedly",
  };
}

function backoffDelay(attempt, {
  initialBackoffMs = DEFAULT_INITIAL_BACKOFF_MS,
  maxBackoffMs = DEFAULT_MAX_BACKOFF_MS,
} = {}) {
  const exponent = Math.max(0, attempt - 1);
  return Math.min(maxBackoffMs, initialBackoffMs * 2 ** exponent);
}

function createAppServerSupervisor({
  restart,
  escalate,
  shouldSuppress = () => null,
  broadcastStatus = () => {},
  logger = console,
  setTimeout: schedule = setTimeout,
  clearTimeout: unschedule = clearTimeout,
  maxAttempts = DEFAULT_MAX_ATTEMPTS,
  initialBackoffMs = DEFAULT_INITIAL_BACKOFF_MS,
  maxBackoffMs = DEFAULT_MAX_BACKOFF_MS,
  healthyUptimeMs = DEFAULT_HEALTHY_UPTIME_MS,
} = {}) {
  if (typeof restart !== "function") {
    throw new Error("createAppServerSupervisor requires a restart function");
  }

  let attempts = 0;
  let inFlight = null;
  let escalation = null;
  let escalated = false;
  let retryTimer = null;
  let healthyTimer = null;
  let pendingFacts = null;
  let disposed = false;

  function clearRetryTimer() {
    if (retryTimer) {
      unschedule(retryTimer);
      retryTimer = null;
    }
  }

  function clearHealthyTimer() {
    if (healthyTimer) {
      unschedule(healthyTimer);
      healthyTimer = null;
    }
  }

  function state() {
    return {
      attempts,
      restarting: inFlight != null || retryTimer != null,
      escalated,
      disposed,
    };
  }

  function markHealthyAfterUptime() {
    clearHealthyTimer();
    healthyTimer = schedule(() => {
      healthyTimer = null;
      if (disposed) {
        return;
      }
      attempts = 0;
    }, healthyUptimeMs);
    healthyTimer?.unref?.();
  }

  function requestEscalation(facts, reason) {
    if (escalated) {
      return escalation;
    }
    escalated = true;
    clearRetryTimer();
    clearHealthyTimer();
    const payload = {
      ...facts,
      attempts,
      reason,
      classification: classifyAppServerExit(facts),
    };
    logger?.error?.(
      "[prototype] app-server supervision exhausted; escalating to Host exit",
      JSON.stringify({
        reason,
        attempts,
        code: payload.code ?? null,
        signal: payload.signal ?? null,
        lastExitReason: facts?.reason ?? null,
      }),
    );
    escalation = Promise.resolve()
      .then(() => escalate(payload))
      .catch((error) => {
        logger?.error?.(
          "[prototype] app-server supervision escalation failed",
          error instanceof Error ? error.message : String(error),
        );
        return {
          ok: false,
          reason: error instanceof Error ? error.message : String(error),
        };
      })
      .finally(() => {
        escalation = null;
      });
    return escalation;
  }

  function scheduleRecovery(facts) {
    const delay = backoffDelay(attempts, { initialBackoffMs, maxBackoffMs });
    broadcastStatus({
      connected: false,
      restarting: true,
      reason: `app-server restarting after exit (attempt ${attempts}/${maxAttempts})`,
      lastExit: facts,
    });
    clearRetryTimer();
    retryTimer = schedule(() => {
      retryTimer = null;
      void runRecovery(facts);
    }, delay);
    retryTimer?.unref?.();
  }

  async function runRecovery(facts) {
    if (disposed || escalated) {
      return;
    }
    if (inFlight) {
      return inFlight;
    }
    const suppression = shouldSuppress();
    if (suppression) {
      logger?.warn?.(
        "[prototype] app-server restart abandoned: Host is already shutting down",
        JSON.stringify({ suppression }),
      );
      return;
    }
    inFlight = (async () => {
      let result;
      try {
        result = await restart({
          attempt: attempts,
          maxAttempts,
          lastExit: facts,
        });
      } catch (error) {
        result = {
          ok: false,
          reason: error instanceof Error ? error.message : String(error),
        };
      }
      inFlight = null;
      if (disposed) {
        return result;
      }
      if (result?.ok === true) {
        broadcastStatus({
          connected: true,
          restarting: false,
          recovered: true,
          reason: `app-server recovered after ${attempts} attempt(s)`,
        });
        markHealthyAfterUptime();
        return result;
      }
      if (attempts >= maxAttempts) {
        await requestEscalation(
          { ...facts, restartFailure: result?.reason ?? null },
          `app-server could not be restarted after ${attempts} attempt(s)`,
        );
        return result;
      }
      // This attempt failed; consume the next slot before scheduling again.
      attempts += 1;
      if (shouldSuppress()) {
        logger?.warn?.(
          "[prototype] app-server restart retry abandoned: Host is already shutting down",
        );
        return result;
      }
      logger?.warn?.(
        "[prototype] app-server restart attempt failed",
        JSON.stringify({ attempt: attempts, reason: result?.reason ?? null }),
      );
      scheduleRecovery({ ...facts, reason: result?.reason ?? facts?.reason ?? null });
      return result;
    })();
    return inFlight;
  }

  async function handleExit(facts = {}) {
    if (disposed || escalated) {
      return { ok: true, skipped: true, reason: "supervision is not active" };
    }
    // A crash before the healthy-uptime window cancels the pending budget
    // reset: the child did not actually stay healthy.
    clearHealthyTimer();
    if (inFlight || retryTimer) {
      // A duplicate exit for an already-supervised crash must not start a
      // second recovery chain.
      return { ok: true, skipped: true, reason: "recovery already in progress" };
    }
    const suppression = shouldSuppress();
    if (suppression) {
      return { ok: true, skipped: true, reason: suppression };
    }
    const classification = classifyAppServerExit(facts);
    if (classification.kind === "expected") {
      return { ok: true, skipped: true, reason: classification.reason };
    }
    if (!classification.recoverable) {
      await requestEscalation(facts, classification.reason);
      return { ok: false, escalated: true, reason: classification.reason };
    }
    attempts += 1;
    pendingFacts = facts;
    if (attempts > maxAttempts) {
      await requestEscalation(
        facts,
        `app-server exited more than ${maxAttempts} time(s) without staying healthy`,
      );
      return { ok: false, escalated: true, reason: "restart budget exhausted" };
    }
    scheduleRecovery(facts);
    return { ok: true, scheduled: true, attempt: attempts };
  }

  function dispose() {
    disposed = true;
    clearRetryTimer();
    clearHealthyTimer();
    pendingFacts = null;
  }

  return {
    handleExit,
    dispose,
    state,
    classify: classifyAppServerExit,
    get pendingFacts() {
      return pendingFacts;
    },
  };
}

module.exports = {
  FATAL_SIGNALS,
  backoffDelay,
  classifyAppServerExit,
  createAppServerSupervisor,
  DEFAULT_INITIAL_BACKOFF_MS,
  DEFAULT_MAX_ATTEMPTS,
  DEFAULT_MAX_BACKOFF_MS,
  DEFAULT_HEALTHY_UPTIME_MS,
};
