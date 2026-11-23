//! Process-wide memory of MCP tools whose input schema cannot be converted.
//!
//! An MCP tool schema is static for the lifetime of a server connection, and a
//! schema the converter rejects stays rejected. Re-running the conversion on
//! every spec build therefore repeats identical work and, worse, repeats the
//! same warning: one install logged ~130k copies of a single rejection and grew
//! `logs_2.sqlite` into hundreds of megabytes, burying real warnings.
//!
//! This module remembers a rejection per `(server, tool)` together with a
//! fingerprint of the schema that produced it. A later build of the same tool
//! with the same schema skips the conversion and stays quiet; the tool is still
//! left out of the spec, and the first rejection is still warned about, so
//! nothing is silently swallowed.
//!
//! The fingerprint is a validity guard, not part of the identity: if the server
//! ever publishes a different schema for the same tool, the guard mismatches and
//! the conversion runs again, so a fixed schema starts working and a newly
//! broken one warns again. Nothing is persisted across processes; a restart
//! starts empty and re-warns once per rejected tool.

use std::collections::HashMap;
use std::collections::VecDeque;
use std::hash::Hash;
use std::hash::Hasher;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::PoisonError;

use crate::planning::ResponsesApiTool;
use crate::planning::mcp_tool_to_deferred_responses_api_tool;
use crate::planning::mcp_tool_to_responses_api_tool;
use mcp_types::ToolInfo;
use serde_json::Value;
use tracing::warn;

/// Cap on remembered rejections.
///
/// Real MCP servers expose tens of tools, so this is never reached in practice.
/// If a misbehaving server churns schemas past it we stop remembering and keep
/// warning rather than grow without bound: correctness is preserved, and only
/// log volume degrades in that pathological case.
const MAX_REMEMBERED_REJECTIONS: usize = 256;

/// Convert one MCP tool for a spec, reusing a remembered rejection.
///
/// Returns `None` when the tool must be skipped, exactly as before. On the first
/// rejection for a tool identity and schema this warns once with `skip_message`;
/// later builds of the same tool and schema skip the conversion and stay silent.
///
/// The identity deliberately excludes the deferred flag: both modes run the same
/// `parse_mcp_tool` validation and only differ in a `defer_loading` marker set
/// afterwards, so a tool that fails one mode fails the other. Keying on the tool
/// alone gives one warning per tool, which is the granularity we want.
pub(crate) fn convert_mcp_tool_for_spec(
    tool: &ToolInfo,
    deferred: bool,
    skip_message: &'static str,
) -> Option<ResponsesApiTool> {
    let key = ToolKey {
        server_name: tool.server_name.clone(),
        tool_name: tool.tool.name.clone(),
    };
    let fingerprint = schema_fingerprint(&tool.tool.input_schema);
    if is_known_rejection(&key, fingerprint) {
        record_skipped_conversion();
        return None;
    }

    let tool_name = tool.canonical_tool_name();
    record_attempted_conversion();
    let conversion = if deferred {
        mcp_tool_to_deferred_responses_api_tool(&tool_name, &tool.tool)
    } else {
        mcp_tool_to_responses_api_tool(&tool_name, &tool.tool)
    };
    match conversion {
        Ok(function) => {
            // A schema that used to be rejected now converts: drop the stale
            // memory so a later failure is reported again.
            forget_rejection(&key);
            Some(function)
        }
        Err(error) => {
            // Only the thread that installs the rejection warns, so concurrent
            // spec builds cannot double-log the same failure.
            if remember_rejection(&key, fingerprint) {
                record_emitted_warning();
                warn!(
                    server_name = %tool.server_name,
                    tool_name = %tool.tool.name,
                    error = %error,
                    "{skip_message}"
                );
            }
            None
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ToolKey {
    server_name: String,
    tool_name: String,
}

struct Rejection {
    schema_fingerprint: u64,
}

#[derive(Default)]
struct RejectionRegistry {
    by_tool: HashMap<ToolKey, Rejection>,
    /// Insertion order, so the cap evicts the oldest rejection instead of
    /// refusing to remember new ones.
    order: VecDeque<ToolKey>,
}

fn registry() -> &'static Mutex<RejectionRegistry> {
    static REGISTRY: LazyLock<Mutex<RejectionRegistry>> =
        LazyLock::new(|| Mutex::new(RejectionRegistry::default()));
    &REGISTRY
}

fn lock_registry() -> std::sync::MutexGuard<'static, RejectionRegistry> {
    registry().lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_known_rejection(key: &ToolKey, fingerprint: u64) -> bool {
    lock_registry()
        .by_tool
        .get(key)
        .is_some_and(|rejection| rejection.schema_fingerprint == fingerprint)
}

/// Remember a rejection, returning whether this call installed it.
fn remember_rejection(key: &ToolKey, fingerprint: u64) -> bool {
    let mut registry = lock_registry();
    if let Some(existing) = registry.by_tool.get(key) {
        if existing.schema_fingerprint == fingerprint {
            return false;
        }
        registry.insert(key.clone(), fingerprint);
        return true;
    }
    registry.insert(key.clone(), fingerprint);
    true
}

impl RejectionRegistry {
    /// Store a rejection, evicting the oldest entry when full.
    ///
    /// Eviction keeps the guarantee that matters: every rejected tool warns
    /// exactly once per process. A tool whose entry was evicted is simply
    /// converted again on its next build, which costs one conversion and one
    /// warning — never a wrong skip, because the entry is gone rather than
    /// stale.
    fn insert(&mut self, key: ToolKey, fingerprint: u64) {
        if self.by_tool.contains_key(&key) {
            self.by_tool.insert(
                key,
                Rejection {
                    schema_fingerprint: fingerprint,
                },
            );
            return;
        }
        while self.order.len() >= MAX_REMEMBERED_REJECTIONS {
            if let Some(evicted) = self.order.pop_front() {
                self.by_tool.remove(&evicted);
            }
        }
        self.order.push_back(key.clone());
        self.by_tool.insert(
            key,
            Rejection {
                schema_fingerprint: fingerprint,
            },
        );
    }
}

fn forget_rejection(key: &ToolKey) {
    lock_registry().by_tool.remove(key);
}

/// Content fingerprint of an MCP input schema.
///
/// Process-local only. `DefaultHasher` is explicitly not a stable algorithm:
/// its output must never be persisted, compared across processes or releases,
/// or used as a cache key in anything durable. It is used here solely to notice
/// that the schema in memory changed since the last rejection, within one
/// process lifetime.
///
/// Two independently salted hashes are combined, so a false match needs a
/// 128-bit collision rather than 64. A false match would keep a tool skipped
/// that might have converted; it can never let a rejected tool through, because
/// the identity still has to match too.
///
/// Object members are hashed commutatively: key order carries no meaning in a
/// JSON schema, and `serde_json::Map` can be either a `BTreeMap` or an
/// `IndexMap` depending on workspace feature unification. Treating order as
/// irrelevant only avoids needless re-conversions.
fn schema_fingerprint(schema: &Value) -> u64 {
    let mut first = std::collections::hash_map::DefaultHasher::new();
    0x9E37_79B9_7F4A_7C15u64.hash(&mut first);
    fingerprint_value(schema, &mut first);

    let mut second = std::collections::hash_map::DefaultHasher::new();
    0xC2B2_AE3D_27D4_EB4Fu64.hash(&mut second);
    fingerprint_value(schema, &mut second);

    first.finish() ^ second.finish().rotate_left(32)
}

fn fingerprint_value(value: &Value, hasher: &mut impl Hasher) {
    match value {
        Value::Null => 0u8.hash(hasher),
        Value::Bool(flag) => {
            1u8.hash(hasher);
            flag.hash(hasher);
        }
        Value::Number(number) => {
            2u8.hash(hasher);
            if let Some(value) = number.as_i64() {
                0u8.hash(hasher);
                value.hash(hasher);
            } else if let Some(value) = number.as_u64() {
                1u8.hash(hasher);
                value.hash(hasher);
            } else if let Some(value) = number.as_f64() {
                2u8.hash(hasher);
                value.to_bits().hash(hasher);
            }
        }
        Value::String(text) => {
            3u8.hash(hasher);
            text.hash(hasher);
        }
        Value::Array(items) => {
            4u8.hash(hasher);
            items.len().hash(hasher);
            for item in items {
                fingerprint_value(item, hasher);
            }
        }
        Value::Object(members) => {
            5u8.hash(hasher);
            members.len().hash(hasher);
            let mut sum = 0u64;
            let mut xor = 0u64;
            for (name, member) in members {
                let mut member_hasher = std::collections::hash_map::DefaultHasher::new();
                name.hash(&mut member_hasher);
                fingerprint_value(member, &mut member_hasher);
                let hash = member_hasher.finish();
                sum = sum.wrapping_add(hash);
                xor ^= hash;
            }
            sum.hash(hasher);
            xor.hash(hasher);
        }
    }
}

/// Counters proving the shortcut is taken. Test-only, so production pays
/// nothing; without them a regression that dropped the memory entirely would
/// still return the right `None`s and leave behaviour-only tests green.
#[cfg(test)]
thread_local! {
    static WARNINGS_EMITTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CONVERSIONS_ATTEMPTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CONVERSIONS_SKIPPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn record_emitted_warning() {
    WARNINGS_EMITTED.with(|count| count.set(count.get() + 1));
}

#[cfg(test)]
fn record_attempted_conversion() {
    CONVERSIONS_ATTEMPTED.with(|count| count.set(count.get() + 1));
}

#[cfg(test)]
fn record_skipped_conversion() {
    CONVERSIONS_SKIPPED.with(|count| count.set(count.get() + 1));
}

#[cfg(not(test))]
fn record_emitted_warning() {}

#[cfg(not(test))]
fn record_attempted_conversion() {}

#[cfg(not(test))]
fn record_skipped_conversion() {}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SchemaConversionStats {
    pub(crate) warnings: usize,
    pub(crate) attempted: usize,
    pub(crate) skipped: usize,
}

/// Read and reset the counters. Test-only.
#[cfg(test)]
pub(crate) fn take_schema_conversion_stats() -> SchemaConversionStats {
    SchemaConversionStats {
        warnings: WARNINGS_EMITTED.with(|count| count.replace(0)),
        attempted: CONVERSIONS_ATTEMPTED.with(|count| count.replace(0)),
        skipped: CONVERSIONS_SKIPPED.with(|count| count.replace(0)),
    }
}

/// Reset the process-wide registry and counters so a test starts clean.
///
/// The registry is a process singleton shared by every test in this binary, so
/// each test that asserts on warnings or conversion counts must call this first;
/// otherwise a rejection installed by another test (in any order) would make a
/// "first build warns" assertion flaky. Tests should still use distinct tool
/// names, because Rust runs tests concurrently and a reset is not exclusive.
#[cfg(test)]
pub(crate) fn reset_registry_for_test() {
    let mut registry = lock_registry();
    registry.by_tool.clear();
    registry.order.clear();
    WARNINGS_EMITTED.with(|count| count.set(0));
    CONVERSIONS_ATTEMPTED.with(|count| count.set(0));
    CONVERSIONS_SKIPPED.with(|count| count.set(0));
}

#[cfg(test)]
#[path = "mcp_schema_rejection_tests.rs"]
mod tests;
