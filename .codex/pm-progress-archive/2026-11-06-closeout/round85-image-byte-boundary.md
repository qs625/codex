# Round85: image byte/data URL boundary limited NO-GO

dev2 base f84531d9a822930ea6e4c069c4359b6a5c29c032, clean before/after.
Owner and fixed reviewer independent read-only NO-GO; no implementation PASS
claim, source edits, Rust/Cargo/fmt/tests/cache or restart.
Full archive+exclusions precise four API/path/crate and generalized image/
base64/dataURL searches found no previous complete closure NO-GO.
Round83 covered only Read variant; historical universal image projection covers
different phase/file sampling. Permissions Error→parser candidate stopped at
existing round23 exclusion: location/Starlark enriched error is real boundary,
no new complete permissions audit.

utils/image/src/lib.rs directly root-exports four public functions:
- base64_image_data_url_payload:58 holds case-insensitive ASCII data:/image/
  eligibility and base64 marker, first-comma split and borrowed payload.
  Callers estimate:92, context-manager/history:701, multi_agent:585.
- decode_base64_image_bytes:50 uses BASE64_STANDARD and typed DecodeError.
  Callers estimate:99,multi_agent:595,stream_events_utils:79,image_generation:488.
- dimensions_from_memory:269 loads image and maps DecodeMemory.
  Callers estimate:106,multi_agent:600,inline dimensions test:485.
- estimate_original_image_data_url_bytes:89 is consumed by history:705.
  Sequential layers retain distinct TRACE→None,32px patches/10000 cap and
  saturated conversion; full URL hash cache stores Option including None,
  computes under lock, poison bypasses cache. No mirrored or unused capability.

History first subtracts eligible payload length; only Original requests use
cached dimensions and failure fallback. Two eligibility calls share one
algorithm; changing contract or cache merely to skip call is not authority
retirement. multi_agent preserves visibility/ambiguity before unsupported URL,
empty payload, invalid base64 and undecodable image distinct RespondToModel.
Stream saving trims raw provider base64 and retains full InvalidRequest decode
diagnostic; tool image generation retains its own error. Raw payload consumers
must not acquire data URL eligibility requirements.

Tests are connected: utils inline cfg module360/361 dimensions481;
context-manager lib history module→history960 path tests includes2167/2204/
2229 payload,2255/2286/2304 eligibility,2345 multiple,2378/2410 Original/cap,
2445 WebP. agent mod multi_agent→inline914 includes1095 invalid four cases,
1017 missing/1034 ambiguous. thread lib stream_events_utils→687/688 path tests
477 save/494 dataURL reject/506 overwrite/528 sanitize/544 nonstandard base64/
554 nonbase64 URL. Adjacent image_generation tests are not all decoder tests.
No orphan test retirement found. Static inventory only: no runtime format,
cache/poison/concurrency or provider recovery E2E coverage claim.

Public alias/group/hidden/no-ignore references checked; no zero-consumer entry.
Deleting thin decode wrapper spreads dependencies without retiring capability;
new combined helper or match rewrite has no proven responsibility gain.
No performance claim. Reopen only with new consumer/complete retirement
evidence. No new architecture/user preference; existing stable rules suffice.
