use std::sync::Arc;
use std::sync::Mutex;
use std::time::Instant;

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
            aggregate.usage.generation.incomplete = true;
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
                sent: None,
                first_output: None,
                generation: None,
                invalid_timing: false,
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
    sent: Option<Instant>,
    first_output: Option<Instant>,
    generation: Option<model_service_api::ModelGenerationUsage>,
    invalid_timing: bool,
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
        let (possible_send, generation) = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if state.finished {
                return;
            }
            state.finished = true;
            (state.possible_send, state.generation.take())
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
        if let Some(generation) = generation {
            usage.generation.merge(&generation);
        } else if possible_send {
            usage.generation.incomplete = true;
        }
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
    fn provider_attempt_context(&self) -> Option<ProviderAttemptContext> {
        Some(self._context)
    }
    fn responses_invalid(&self) {
        if let Ok(mut state) = self.state.lock() && !state.finished { state.invalid_timing = true; }
    }
    fn send_started(&self) {
        if let Ok(mut state) = self.state.lock() && !state.finished {
            if state.sent.is_some() { state.invalid_timing = true; }
            else { state.sent = Some(Instant::now()); }
        }
    }

    fn responses_output_observed(&self) {
        if let Ok(mut state) = self.state.lock() && !state.finished && state.generation.is_none()
            && state.first_output.is_none()
        {
            state.first_output = Some(Instant::now());
        }
    }

    fn responses_completed(&self, source: &SourceTokenUsage, stream_complete: bool) {
        if let Ok(mut state) = self.state.lock() && !state.finished && state.generation.is_none() {
            state.generation = Some(generation_sample(
                if state.invalid_timing { None } else { state.sent }, state.first_output, Instant::now(), source,
                stream_complete,
            ));
        }
    }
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
        if let Ok(mut state) = self.state.lock()
            && !state.finished
        {
            let sent = if state.invalid_timing { None } else { state.sent };
            let missing_pump = state.generation.is_none();
            let generation = state.generation.get_or_insert_with(Default::default);
            generation.incomplete |= missing_pump;
            if generation.generation_rate.completed_attempts == 0 {
                generation.generation_rate = generation_rate_sample(sent, Instant::now(), usage);
            }
        }
        self.finish(Some(usage), false);
    }

    fn missing_terminal(&self) {
        self.finish(None, false);
    }
}

fn generation_sample(
    sent: Option<Instant>, first: Option<Instant>, completed: Instant,
    source: &SourceTokenUsage, stream_complete: bool,
) -> model_service_api::ModelGenerationUsage {
    let mut sample = model_service_api::ModelGenerationUsage { completed_attempts: 1, ..Default::default() };
    let Some((sent, first)) = sent.zip(first) else { return sample; };
    let Some(ttft) = first.checked_duration_since(sent) else { return sample; };
    if completed < first { return sample; }
    sample.ttft_samples = 1;
    sample.ttft_total_micros = ttft.as_micros();
    if stream_complete
        && let (SourceTokenCount::Integer { value: output }, SourceTokenCount::Integer { value: 0 })
            = (&source.output_tokens, &source.reasoning_output_tokens)
        && *output >= 0
        && let Some(duration) = completed.checked_duration_since(first)
        && duration.as_micros() > 0
    {
        sample.output_samples = 1;
        sample.output_tokens = *output as u128;
        sample.output_total_micros = duration.as_micros();
    }
    sample
}

fn generation_rate_sample(
    sent: Option<Instant>,
    completed: Instant,
    source: &SourceTokenUsage,
) -> model_service_api::ModelGenerationRateUsage {
    let mut sample = model_service_api::ModelGenerationRateUsage {
        completed_attempts: 1, ..Default::default()
    };
    if let Some(sent) = sent
        && let Some(duration) = completed.checked_duration_since(sent)
        && duration.as_micros() > 0
        && let SourceTokenCount::Integer { value: output } = &source.output_tokens
        && *output >= 0
    {
        sample.samples = 1;
        sample.output_tokens = *output as u128;
        sample.total_micros = duration.as_micros();
    }
    sample
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.finish(None, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn generation_rate_total_including_reasoning_uses_complete_elapsed() {
        let start = Instant::now();
        // The selected telebot attempt: raw total 349 includes reasoning 78.
        for reasoning in [
            SourceTokenCount::Integer { value: 78 },
            SourceTokenCount::Integer { value: 0 },
            SourceTokenCount::Missing,
            SourceTokenCount::Invalid,
        ] {
            let source = SourceTokenUsage {
                output_tokens: SourceTokenCount::Integer { value: 349 },
                reasoning_output_tokens: reasoning,
                ..Default::default()
            };
            let sample = generation_rate_sample(Some(start), start + Duration::from_secs(2), &source);
            assert_eq!((sample.completed_attempts, sample.samples, sample.output_tokens, sample.total_micros),
                (1, 1, 349, 2_000_000));
        }
        for output in [SourceTokenCount::Missing, SourceTokenCount::Invalid, SourceTokenCount::Integer { value: -1 }] {
            let sample = generation_rate_sample(Some(start), start + Duration::from_secs(1),
                &SourceTokenUsage { output_tokens: output, ..Default::default() });
            assert_eq!((sample.completed_attempts, sample.samples), (1, 0));
        }
        let zero = SourceTokenUsage { output_tokens: SourceTokenCount::Integer { value: 0 }, ..Default::default() };
        assert_eq!(generation_rate_sample(Some(start), start + Duration::from_micros(1), &zero).samples, 1);
        assert_eq!(generation_rate_sample(Some(start), start, &zero).samples, 0);
        assert_eq!(generation_rate_sample(None, start, &zero).samples, 0);
    }

    #[test]
    fn generation_rate_retry_cancel_and_duplicate_terminal_have_one_owner() {
        let observation = create_observation();
        let invocation = observation.observer().unwrap().enter();
        let cancelled = invocation.begin_attempt(context(), ModelUsageTransport::Http);
        cancelled.possible_send();
        cancelled.send_started();
        cancelled.missing_terminal();
        let completed = invocation.begin_attempt(context(), ModelUsageTransport::Http);
        completed.possible_send();
        completed.send_started();
        std::thread::sleep(Duration::from_millis(1));
        let source = SourceTokenUsage { output_tokens: SourceTokenCount::Integer { value: 349 }, ..Default::default() };
        completed.source_completed(&source);
        completed.source_completed(&source);
        completed.missing_terminal();
        let missing_usage = invocation.begin_attempt(context(), ModelUsageTransport::Http);
        missing_usage.possible_send();
        missing_usage.send_started();
        missing_usage.source_completed(&SourceTokenUsage::default());
        drop(invocation);
        let usage = observation.finish();
        assert_eq!(usage.generation.generation_rate.completed_attempts, 2);
        assert_eq!(usage.generation.generation_rate.samples, 1);
        assert_eq!(usage.generation.generation_rate.output_tokens, 349);
        assert!(usage.generation.incomplete);
    }

    #[test]
    fn generation_uses_independent_completed_counts_and_ratio_of_sums() {
        let start = Instant::now();
        let source = |output, reasoning| SourceTokenUsage {
            output_tokens: SourceTokenCount::Integer { value: output },
            reasoning_output_tokens: reasoning, ..Default::default()
        };
        let first = generation_sample(Some(start), Some(start + Duration::from_millis(10)),
            start + Duration::from_millis(110), &source(10, SourceTokenCount::Integer { value: 0 }), true);
        let second = generation_sample(Some(start), Some(start + Duration::from_millis(30)),
            start + Duration::from_millis(330), &source(90, SourceTokenCount::Integer { value: 0 }), true);
        let mut total = first;
        total.merge(&second);
        assert_eq!((total.ttft_samples, total.ttft_total_micros), (2, 40_000));
        assert_eq!((total.output_samples, total.output_tokens, total.output_total_micros), (2, 100, 400_000));
        // 250 tok/s is ratio-of-sums, unlike mean(100,300)=200.
        assert_eq!(total.output_tokens * 1_000_000 / total.output_total_micros, 250);
        for reasoning in [SourceTokenCount::Missing, SourceTokenCount::Invalid, SourceTokenCount::Integer { value: 1 }] {
            let excluded = generation_sample(Some(start), Some(start + Duration::from_millis(1)),
                start + Duration::from_millis(2), &source(10, reasoning), true);
            assert_eq!((excluded.completed_attempts, excluded.ttft_samples, excluded.output_samples), (1, 1, 0));
        }
        let zero = generation_sample(Some(start), Some(start), start + Duration::from_micros(1),
            &source(0, SourceTokenCount::Integer { value: 0 }), true);
        assert_eq!((zero.output_samples, zero.output_tokens), (1, 0));
        assert_eq!(generation_sample(Some(start), Some(start), start, &source(0, SourceTokenCount::Integer { value: 0 }), true).output_samples, 0);
        assert_eq!(generation_sample(None, Some(start), start, &source(1, SourceTokenCount::Integer { value: 0 }), true).ttft_samples, 0);
    }

    #[test]
    fn pump_completion_is_once_only_and_survives_later_missing_terminal() {
        let observation = create_observation();
        let invocation = observation.observer().unwrap().enter();
        let attempt = invocation.begin_attempt(context(), ModelUsageTransport::Http);
        attempt.possible_send();
        attempt.send_started();
        attempt.responses_output_observed();
        let source = SourceTokenUsage {
            output_tokens: SourceTokenCount::Integer { value: 5 },
            reasoning_output_tokens: SourceTokenCount::Integer { value: 0 }, ..Default::default()
        };
        attempt.responses_completed(&source, true);
        attempt.responses_completed(&source, true);
        attempt.missing_terminal();
        drop(invocation);
        let usage = observation.finish();
        assert_eq!(usage.generation.completed_attempts, 1);
        assert_eq!(usage.generation.ttft_samples, 1);
        assert_eq!(usage.ended_requests, None);
        assert_eq!(usage.reported_requests, 0);
    }

    #[test]
    fn cancelled_chat_and_frozen_work_do_not_manufacture_timing() {
        let observation = create_observation();
        let invocation = observation.observer().unwrap().enter();
        let attempt = invocation.begin_attempt(context(), ModelUsageTransport::Http);
        attempt.possible_send();
        attempt.send_started();
        attempt.source_completed(&source(10, 0)); // Chat/synthetic completion has no pump facts.
        drop(invocation);
        let usage = observation.finish();
        assert_eq!(usage.generation.ttft_samples, 0);
        assert!(usage.generation.incomplete);
        let observation = create_observation();
        let invocation = observation.observer().unwrap().enter();
        let attempt = invocation.begin_attempt(context(), ModelUsageTransport::Websocket);
        attempt.send_started();
        attempt.responses_output_observed();
        let frozen = observation.finish();
        attempt.responses_completed(&source(10, 0), true);
        assert_eq!(frozen.generation.ttft_samples, 0);
        assert!(frozen.generation.incomplete);
    }

    fn source(input: i64, cached: i64) -> SourceTokenUsage {
        SourceTokenUsage {
            input_tokens: SourceTokenCount::Integer { value: input },
            cached_input_tokens: SourceTokenCount::Integer { value: cached },
            ..Default::default()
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
        assert_eq!(usage.generation.completed_attempts, 0);
        assert_eq!(usage.generation.ttft_samples, 0);
        assert_eq!(usage.generation.output_samples, 0);
    }

    #[test]
    fn failed_http_attempt_does_not_supply_the_retry_generation_sample() {
        let observation = create_observation();
        let invocation = observation.observer().unwrap().enter();
        let failed = invocation.begin_attempt(context(), ModelUsageTransport::Http);
        failed.possible_send();
        failed.send_started();
        failed.responses_output_observed();
        failed.missing_terminal();
        let retry = invocation.begin_attempt(ProviderAttemptContext {
            logical_request_id: context().logical_request_id,
            send_ordinal: 2,
        }, ModelUsageTransport::Http);
        retry.possible_send();
        retry.send_started();
        let source = SourceTokenUsage {
            output_tokens: SourceTokenCount::Integer { value: 7 },
            reasoning_output_tokens: SourceTokenCount::Integer { value: 0 },
            ..Default::default()
        };
        // The failed attempt's first output must not make a final-only retry eligible.
        retry.responses_completed(&source, true);
        retry.source_completed(&source);
        drop(invocation);
        let usage = observation.finish();
        assert_eq!(usage.generation.completed_attempts, 1);
        assert_eq!(usage.generation.ttft_samples, 0);
        assert_eq!(usage.generation.output_samples, 0);
        assert!(usage.generation.incomplete);
    }

    #[test]
    fn missing_and_invalid_fields_are_not_normalized_to_zero() {
        for (source, missing, invalid) in [
            (SourceTokenUsage::default(), true, false),
            (SourceTokenUsage { input_tokens: SourceTokenCount::Missing,
                cached_input_tokens: SourceTokenCount::Integer { value: 0 }, ..Default::default() }, true, false),
            (SourceTokenUsage { input_tokens: SourceTokenCount::Integer { value: 10 },
                cached_input_tokens: SourceTokenCount::Missing, ..Default::default() }, true, false),
            (SourceTokenUsage { input_tokens: SourceTokenCount::Invalid,
                cached_input_tokens: SourceTokenCount::Integer { value: 0 }, ..Default::default() }, false, true),
            (SourceTokenUsage { input_tokens: SourceTokenCount::Integer { value: 10 },
                cached_input_tokens: SourceTokenCount::Invalid, ..Default::default() }, false, true),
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
            state: Mutex::new(AttemptState {
                possible_send: true, finished: false, sent: None,
                first_output: None, generation: None, invalid_timing: false,
            }),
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
