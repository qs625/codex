use std::sync::Arc;
use std::sync::Mutex;

use model_service_api::ModelRequestUsage;
use model_service_api::ModelUsageAttempt;
use model_service_api::ModelUsageInvocation;
use model_service_api::ModelUsageObservation;
use model_service_api::ModelUsageObserver;
use model_service_api::ModelUsageTransport;
use model_service_api::ProviderAttemptContext;
use protocol::protocol::SourceTokenCount;
use protocol::protocol::SourceTokenUsage;

pub(crate) fn create_observation() -> Box<dyn ModelUsageObservation> {
    Box::new(Observation {
        aggregate: Arc::new(Mutex::new(Aggregate {
            entered: false,
            frozen: false,
            outstanding: 0,
            usage: ModelRequestUsage {
                ended_requests: Some(0),
                ..Default::default()
            },
        })),
    })
}

struct Aggregate {
    entered: bool,
    frozen: bool,
    outstanding: usize,
    usage: ModelRequestUsage,
}

struct Observation {
    aggregate: Arc<Mutex<Aggregate>>,
}

impl ModelUsageObservation for Observation {
    fn observer(&self) -> Option<Arc<dyn ModelUsageObserver>> {
        Some(Arc::new(Observer(Arc::clone(&self.aggregate))))
    }

    fn finish(self: Box<Self>) -> ModelRequestUsage {
        let Ok(mut aggregate) = self.aggregate.lock() else {
            return ModelRequestUsage::default();
        };
        aggregate.frozen = true;
        if !aggregate.entered || aggregate.outstanding != 0 {
            aggregate.usage.ended_requests = None;
        }
        aggregate.usage.clone()
    }
}

struct Observer(Arc<Mutex<Aggregate>>);

impl ModelUsageObserver for Observer {
    fn enter(&self) -> Arc<dyn ModelUsageInvocation> {
        let registered = if let Ok(mut aggregate) = self.0.lock() {
            if aggregate.frozen {
                false
            } else {
                aggregate.entered = true;
                aggregate.outstanding += 1;
                true
            }
        } else {
            false
        };
        Arc::new(Invocation {
            aggregate: Arc::clone(&self.0),
            registered,
        })
    }
}

struct Invocation {
    aggregate: Arc<Mutex<Aggregate>>,
    registered: bool,
}

impl ModelUsageInvocation for Invocation {
    fn begin_attempt(
        &self,
        context: ProviderAttemptContext,
        transport: ModelUsageTransport,
    ) -> Arc<dyn ModelUsageAttempt> {
        let registered = if let Ok(mut aggregate) = self.aggregate.lock() {
            if !self.registered || aggregate.frozen {
                false
            } else {
                aggregate.outstanding += 1;
                true
            }
        } else {
            false
        };
        Arc::new(Attempt {
            aggregate: Arc::clone(&self.aggregate),
            registered,
            _context: context,
            transport,
            state: Mutex::new(AttemptState {
                possible_send: false,
                finished: false,
            }),
        })
    }
}

impl Drop for Invocation {
    fn drop(&mut self) {
        if self.registered
            && let Ok(mut aggregate) = self.aggregate.lock()
            && !aggregate.frozen
        {
            aggregate.outstanding -= 1;
        }
    }
}

struct AttemptState {
    possible_send: bool,
    finished: bool,
}

struct Attempt {
    aggregate: Arc<Mutex<Aggregate>>,
    registered: bool,
    _context: ProviderAttemptContext,
    transport: ModelUsageTransport,
    state: Mutex<AttemptState>,
}

impl Attempt {
    fn finish(&self, source: Option<&SourceTokenUsage>, proved_no_send: bool) {
        let possible_send = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if state.finished {
                return;
            }
            state.finished = true;
            state.possible_send
        };
        // Outstanding is deliberately NOT decremented before acquiring this
        // lock: a concurrent invocation freeze must still see this attempt.
        let Ok(mut aggregate) = self.aggregate.lock() else {
            return;
        };
        if !self.registered || aggregate.frozen {
            return;
        }
        aggregate.outstanding -= 1;
        if proved_no_send {
            return;
        }
        let usage = &mut aggregate.usage;
        if let Some(source) = source {
            if self.transport == ModelUsageTransport::Websocket && possible_send {
                usage.ended_requests = usage.ended_requests.and_then(|value| value.checked_add(1));
            } else {
                // HTTP/Chat cannot prove the hidden native request scope.
                usage.ended_requests = None;
            }
            match (&source.input_tokens, &source.cached_input_tokens) {
                (SourceTokenCount::Missing, _) | (_, SourceTokenCount::Missing) => {
                    usage.missing_usage = true;
                }
                (
                    SourceTokenCount::Integer { value: input },
                    SourceTokenCount::Integer { value: cached },
                ) if *input >= 0 && *cached >= 0 && cached <= input => {
                    match (
                        usage.reported_requests.checked_add(1),
                        usage.input_tokens.checked_add(*input as u128),
                        usage.cached_input_tokens.checked_add(*cached as u128),
                    ) {
                        (Some(reported), Some(input), Some(cached)) => {
                            usage.reported_requests = reported;
                            usage.input_tokens = input;
                            usage.cached_input_tokens = cached;
                        }
                        _ => usage.overflow = true,
                    }
                }
                _ => usage.invalid_counts = true,
            }
        } else if possible_send {
            usage.ended_requests = None;
            usage.missing_usage = true;
        }
    }
}

impl ModelUsageAttempt for Attempt {
    fn possible_send(&self) {
        if let Ok(mut state) = self.state.lock()
            && !state.finished
        {
            state.possible_send = true;
        }
    }

    fn no_send(&self) {
        self.finish(None, true);
    }

    fn source_completed(&self, usage: &SourceTokenUsage) {
        self.finish(Some(usage), false);
    }

    fn missing_terminal(&self) {
        self.finish(None, false);
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.finish(None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(input: i64, cached: i64) -> SourceTokenUsage {
        SourceTokenUsage {
            input_tokens: SourceTokenCount::Integer { value: input },
            cached_input_tokens: SourceTokenCount::Integer { value: cached },
        }
    }

    fn context() -> ProviderAttemptContext {
        ProviderAttemptContext { logical_request_id: 1, send_ordinal: 1 }
    }

    #[test]
    fn websocket_terminal_is_counted_once_after_invocation_closes() {
        let observation = create_observation();
        let invocation = observation.observer().unwrap().enter();
        let attempt = invocation.begin_attempt(context(), ModelUsageTransport::Websocket);
        attempt.possible_send();
        attempt.source_completed(&source(100, 0));
        attempt.source_completed(&source(100, 50));
        drop(invocation);
        let usage = observation.finish();
        assert_eq!(usage.ended_requests, Some(1));
        assert_eq!(usage.reported_requests, 1);
        assert_eq!(usage.input_tokens, 100);
        assert_eq!(usage.cached_input_tokens, 0);
    }

    #[test]
    fn open_root_or_attempt_prevents_complete_coverage() {
        for keep_root in [false, true] {
            let observation = create_observation();
            let invocation = observation.observer().unwrap().enter();
            let attempt = invocation.begin_attempt(context(), ModelUsageTransport::Websocket);
            attempt.possible_send();
            if keep_root {
                attempt.source_completed(&source(10, 5));
            } else {
                drop(invocation);
            }
            let usage = observation.finish();
            assert_eq!(usage.ended_requests, None);
            // Completion arriving after freeze cannot mutate the returned receipt.
            attempt.source_completed(&source(10, 5));
            assert_eq!(usage.reported_requests, u64::from(keep_root));
        }
    }

    #[test]
    fn http_retains_source_numerator_without_claiming_scope() {
        let observation = create_observation();
        let invocation = observation.observer().unwrap().enter();
        let attempt = invocation.begin_attempt(context(), ModelUsageTransport::Http);
        attempt.possible_send();
        attempt.source_completed(&source(10, 5));
        drop(invocation);
        let usage = observation.finish();
        assert_eq!(usage.ended_requests, None);
        assert_eq!(usage.reported_requests, 1);
        assert_eq!(usage.cached_input_tokens, 5);
    }

    #[test]
    fn proven_unsent_attempt_does_not_add_a_request() {
        let observation = create_observation();
        let invocation = observation.observer().unwrap().enter();
        let attempt = invocation.begin_attempt(context(), ModelUsageTransport::Websocket);
        attempt.possible_send();
        attempt.no_send();
        drop(invocation);
        let usage = observation.finish();
        assert_eq!(usage.ended_requests, Some(0));
        assert_eq!(usage.reported_requests, 0);
    }

    #[test]
    fn missing_and_invalid_fields_are_not_normalized_to_zero() {
        for (source, missing, invalid) in [
            (SourceTokenUsage::default(), true, false),
            (SourceTokenUsage { input_tokens: SourceTokenCount::Missing,
                cached_input_tokens: SourceTokenCount::Integer { value: 0 } }, true, false),
            (SourceTokenUsage { input_tokens: SourceTokenCount::Integer { value: 10 },
                cached_input_tokens: SourceTokenCount::Missing }, true, false),
            (SourceTokenUsage { input_tokens: SourceTokenCount::Invalid,
                cached_input_tokens: SourceTokenCount::Integer { value: 0 } }, false, true),
            (SourceTokenUsage { input_tokens: SourceTokenCount::Integer { value: 10 },
                cached_input_tokens: SourceTokenCount::Invalid }, false, true),
            (source(-1, 0), false, true),
            (source(1, 2), false, true),
        ] {
            let observation = create_observation();
            let invocation = observation.observer().unwrap().enter();
            let attempt = invocation.begin_attempt(context(), ModelUsageTransport::Websocket);
            attempt.possible_send();
            attempt.source_completed(&source);
            drop(invocation);
            let usage = observation.finish();
            assert_eq!(usage.ended_requests, Some(1));
            assert_eq!(usage.reported_requests, 0);
            assert_eq!(usage.missing_usage, missing);
            assert_eq!(usage.invalid_counts, invalid);
        }
    }

    #[test]
    fn mixed_valid_missing_and_invalid_source_pairs_keep_only_confirmed_totals() {
        for transport in [ModelUsageTransport::Http, ModelUsageTransport::Websocket] {
            let observation = create_observation();
            let invocation = observation.observer().unwrap().enter();
            for usage in [source(100, 0), SourceTokenUsage::default(), source(1, 2), source(100, 50)] {
                let attempt = invocation.begin_attempt(context(), transport);
                attempt.possible_send();
                attempt.source_completed(&usage);
            }
            drop(invocation);
            let usage = observation.finish();
            assert_eq!(usage.reported_requests, 2);
            assert_eq!(usage.input_tokens, 200);
            assert_eq!(usage.cached_input_tokens, 50);
            assert!(usage.missing_usage);
            assert!(usage.invalid_counts);
            assert_eq!(usage.ended_requests, if transport == ModelUsageTransport::Http { None } else { Some(4) });
        }
    }

    #[test]
    fn freeze_before_terminal_contribution_rejects_late_counts() {
        // Hold the aggregate lock while a completion marks its local terminal
        // state. The attempt must remain outstanding until its counts merge.
        let aggregate = Arc::new(Mutex::new(Aggregate {
            entered: true,
            frozen: false,
            outstanding: 1,
            usage: ModelRequestUsage { ended_requests: Some(0), ..Default::default() },
        }));
        let attempt = Arc::new(Attempt {
            aggregate: Arc::clone(&aggregate),
            registered: true,
            _context: context(),
            transport: ModelUsageTransport::Websocket,
            state: Mutex::new(AttemptState { possible_send: true, finished: false }),
        });
        let mut locked = aggregate.lock().unwrap();
        let completing = Arc::clone(&attempt);
        let worker = std::thread::spawn(move || completing.source_completed(&source(10, 5)));
        // Either completion has not acquired its local lock yet or it is
        // waiting for aggregate; both must still expose an outstanding lease.
        assert_eq!(locked.outstanding, 1);
        locked.frozen = true;
        locked.usage.ended_requests = None;
        drop(locked);
        worker.join().unwrap();
        let locked = aggregate.lock().unwrap();
        assert_eq!(locked.usage.reported_requests, 0);
        assert_eq!(locked.usage.ended_requests, None);
    }
}
