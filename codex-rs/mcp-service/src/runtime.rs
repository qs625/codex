//! Runtime support for Model Context Protocol (MCP) servers.
//!
//! This module contains data that describes the runtime environment in which MCP
//! servers execute, plus the sandbox state payload sent to capable servers and a
//! tiny shared metrics helper. Transport startup and orchestration live in
//! [`crate::rmcp_client`] and [`crate::connection_manager`].

use std::time::Duration;

pub use mcp_types::SandboxState;
pub(crate) fn emit_duration(metric: &str, duration: Duration, tags: &[(&str, &str)]) {
    metrics_api::record_global_duration(metric, duration, tags);
}

/// Resident set size of a local process, in bytes.
///
/// This is opt-in diagnostics only, so it stays dependency-free: macOS uses
/// `proc_pidinfo(PROC_PIDTASKINFO)`, Linux reads `/proc/<pid>/statm`. Remote
/// executor children are not visible from this process and report `None`.
#[cfg(target_os = "macos")]
pub(crate) fn process_rss_bytes(pid: u32) -> Option<u64> {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct ProcTaskInfo {
        pti_virtual_size: u64,
        pti_resident_size: u64,
        pti_total_user: u64,
        pti_total_system: u64,
        pti_threads_user: u64,
        pti_threads_system: u64,
        pti_policy: i32,
        pti_faults: i32,
        pti_pageins: i32,
        pti_cow_faults: i32,
        pti_messages_sent: i32,
        pti_messages_received: i32,
        pti_syscalls_mach: i32,
        pti_syscalls_unix: i32,
        pti_csw: i32,
        pti_threadnum: i32,
        pti_numrunning: i32,
        pti_priority: i32,
    }

    const PROC_PIDTASKINFO: i32 = 4;

    unsafe extern "C" {
        fn proc_pidinfo(
            pid: i32,
            flavor: i32,
            arg: u64,
            buffer: *mut libc::c_void,
            buffersize: i32,
        ) -> i32;
    }

    let mut info = ProcTaskInfo::default();
    let expected = std::mem::size_of::<ProcTaskInfo>() as i32;
    let read = unsafe {
        proc_pidinfo(
            pid as i32,
            PROC_PIDTASKINFO,
            0,
            (&mut info as *mut ProcTaskInfo).cast(),
            expected,
        )
    };
    (read == expected).then_some(info.pti_resident_size)
}

#[cfg(target_os = "linux")]
pub(crate) fn process_rss_bytes(pid: u32) -> Option<u64> {
    let statm = std::fs::read_to_string(format!("/proc/{pid}/statm")).ok()?;
    let resident_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    (page_size > 0).then(|| resident_pages * page_size as u64)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn process_rss_bytes(_pid: u32) -> Option<u64> {
    None
}

/// Record that a child MCP server finished `initialize` + `tools/list`.
///
/// Gated by the same opt-in marker as the rest of the MCP child diagnostics so
/// a normal install pays only a relaxed atomic load. The pid and RSS are what
/// let an idle-release threshold be argued from real process sizes instead of
/// guesses.
pub(crate) fn emit_mcp_child_ready(
    server: &str,
    thread_id: Option<&str>,
    pid: Option<u32>,
    startup_ms: f64,
    segments: McpChildStartupSegments,
) {
    if !model_service::ProviderPhase::enabled() {
        return;
    }
    let rss_bytes = pid.and_then(process_rss_bytes);
    tracing::info!(
        target: "app_server.performance",
        event = "mcp_child_ready",
        server,
        thread_id,
        pid = pid.map(i64::from),
        rss_bytes = rss_bytes.map(|bytes| bytes as i64),
        startup_ms,
        initialize_ms = segments.initialize_ms,
        tools_list_ms = segments.tools_list_ms,
        cache_write_ms = segments.cache_write_ms,
        filter_ms = segments.filter_ms,
        tool_count = segments.tool_count,
        "mcp child ready"
    );
}

/// Per-phase wall-clock breakdown of a single MCP child startup.
///
/// The phases are a prefix of `start_server_task` in source order, so the
/// remaining `startup_ms - (initialize + tools_list + cache_write + filter)`
/// is the surrounding scaffolding (client construction, catalog move, the
/// ready-event itself). This is what lets a slow `codex_apps` startup be
/// attributed to the remote round trips instead of local per-tool work.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct McpChildStartupSegments {
    pub initialize_ms: f64,
    pub tools_list_ms: f64,
    pub cache_write_ms: f64,
    pub filter_ms: f64,
    pub tool_count: i64,
}
