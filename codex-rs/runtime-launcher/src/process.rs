use serde::Deserialize;
use serde::Serialize;
use std::fmt;
use std::io;
use std::time::Duration;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessIdentity {
    pub pid: i32,
    pub start_identity: u64,
}

impl ProcessIdentity {
    pub fn observe(pid: i32) -> io::Result<Option<Self>> {
        Ok(process_record(pid)?.map(|record| record.identity))
    }

    pub fn is_alive(self) -> io::Result<bool> {
        Ok(Self::observe(self.pid)? == Some(self))
    }
}

struct ProcessRecord {
    identity: ProcessIdentity,
    group: i32,
    zombie: bool,
}

// The caller must retain the unreaped direct child until this gate succeeds.
// A waitid(WNOWAIT) zombie pins its PID/PGID against reuse while descendants
// are signalled. Never infer ownership from an unanchored numeric PGID.
pub fn terminate_owned_group(
    leader: ProcessIdentity,
    policy: TerminationPolicy,
) -> Result<(), ProcessCleanupError> {
    let signal = |signal| -> Result<(), ProcessCleanupError> {
        let record = process_record(leader.pid)?.ok_or_else(|| {
            io::Error::other("owned group leader disappeared before cleanup")
        })?;
        if record.identity != leader || record.group != leader.pid || leader.pid <= 1
            || unsafe { libc::getpgrp() } == leader.pid {
            return Err(io::Error::other("owned process group identity changed").into());
        }
        // Darwin killpg skips zombies and returns EPERM when they are the
        // only members. Prove no live work remains instead of signalling it.
        if !platform::group_has_live_members(leader.pid)? {
            return Ok(());
        }
        if unsafe { libc::kill(-leader.pid, signal) } != 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                // Members may finish between inventory and signal. Never
                // treat EPERM as success unless a fresh inventory proves it.
                if error.raw_os_error() == Some(libc::EPERM)
                    && !platform::group_has_live_members(leader.pid)? {
                    return Ok(());
                }
                return Err(error.into());
            }
        }
        Ok(())
    };
    signal(libc::SIGTERM)?;
    if wait_for_group_exit(leader.pid, policy.term_timeout, policy.poll_interval)? {
        return Ok(());
    }
    signal(libc::SIGKILL)?;
    if wait_for_group_exit(leader.pid, policy.kill_timeout, policy.poll_interval)? {
        return Ok(());
    }
    Err(ProcessCleanupError::TimedOut(format!("owned group {} still has live members", leader.pid)))
}

fn wait_for_group_exit(group: i32, timeout: Duration, interval: Duration) -> io::Result<bool> {
    let deadline = Instant::now() + timeout;
    loop {
        if !platform::group_has_live_members(group)? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(interval.min(deadline.saturating_duration_since(Instant::now())));
    }
}

pub fn wait_without_reaping(pid: i32) -> io::Result<()> {
    loop {
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let result = unsafe {
            libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT)
        };
        if result == 0 { return Ok(()); }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted { return Err(error); }
    }
}

pub fn group_is_gone(group: i32) -> io::Result<bool> {
    if unsafe { libc::kill(-group, 0) } == 0 { return Ok(false); }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) { Ok(true) } else { Err(error) }
}

#[cfg(test)]
pub(crate) fn record_test_group(identity: ProcessIdentity) {
    use std::io::Write;
    if let Some(path) = std::env::var_os("R330_GROUP_JOURNAL") {
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).expect("test group journal");
        let owner = ProcessIdentity::observe(unsafe { libc::getpid() }).expect("test owner").expect("owner identity");
        writeln!(file, "{} {} {} {}", identity.pid, identity.start_identity, owner.pid, owner.start_identity).expect("journal identity");
        file.flush().expect("journal flush");
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TerminationPolicy {
    pub term_timeout: Duration,
    pub kill_timeout: Duration,
    pub poll_interval: Duration,
}

impl Default for TerminationPolicy {
    fn default() -> Self {
        Self {
            term_timeout: Duration::from_secs(5),
            kill_timeout: Duration::from_secs(5),
            poll_interval: Duration::from_millis(25),
        }
    }
}

#[derive(Debug)]
pub enum ProcessCleanupError {
    Io(io::Error),
    TimedOut(String),
}

impl fmt::Display for ProcessCleanupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::TimedOut(message) => write!(formatter, "process cleanup timed out: {message}"),
        }
    }
}

impl std::error::Error for ProcessCleanupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::TimedOut(_) => None,
        }
    }
}

impl From<io::Error> for ProcessCleanupError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn terminate_identity_and_wait(
    target: ProcessIdentity,
    policy: TerminationPolicy,
) -> Result<(), ProcessCleanupError> {
    signal_identity(target, libc::SIGTERM)?;
    if wait_for_identity_exit(target, policy.term_timeout, policy.poll_interval)? {
        return Ok(());
    }
    signal_identity(target, libc::SIGKILL)?;
    if wait_for_identity_exit(target, policy.kill_timeout, policy.poll_interval)? {
        return Ok(());
    }
    Err(ProcessCleanupError::TimedOut(format!(
        "payload identity {}/{} is still alive after SIGKILL",
        target.pid, target.start_identity
    )))
}

fn process_record(pid: i32) -> io::Result<Option<ProcessRecord>> {
    platform::process_record(pid)
}

fn wait_for_identity_exit(
    target: ProcessIdentity,
    timeout: Duration,
    poll_interval: Duration,
) -> Result<bool, ProcessCleanupError> {
    let deadline = Instant::now() + timeout;
    loop {
        if !target.is_alive()? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(poll_interval.min(deadline.saturating_duration_since(Instant::now())));
    }
}

fn signal_identity(identity: ProcessIdentity, signal: i32) -> io::Result<bool> {
    if !identity.is_alive()? {
        return Ok(false);
    }
    let result = unsafe { libc::kill(identity.pid, signal) };
    if result == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        Ok(false)
    } else {
        Err(error)
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::fs;

    pub(super) fn process_record(pid: i32) -> io::Result<Option<ProcessRecord>> {
        let path = format!("/proc/{pid}/stat");
        let stat = match fs::read_to_string(&path) {
            Ok(stat) => stat,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Err(error),
            Err(error) => return Err(error),
        };
        parse_proc_stat(&stat).map(Some)
    }

    pub(super) fn group_has_live_members(group: i32) -> io::Result<bool> {
        for entry in fs::read_dir("/proc")? {
            let entry = entry?;
            let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse().ok()) else { continue };
            if let Some(record) = process_record(pid)? {
                if record.group == group && !record.zombie { return Ok(true); }
            }
        }
        Ok(false)
    }

    fn parse_proc_stat(stat: &str) -> io::Result<ProcessRecord> {
        let open = stat.find('(').ok_or_else(invalid_stat)?;
        let close = stat.rfind(')').ok_or_else(invalid_stat)?;
        if close <= open {
            return Err(invalid_stat());
        }
        let pid = stat[..open]
            .trim()
            .parse::<i32>()
            .map_err(|_| invalid_stat())?;
        let fields = stat[close + 1..].split_whitespace().collect::<Vec<_>>();
        if fields.len() <= 19 {
            return Err(invalid_stat());
        }
        let start_identity = fields[19].parse::<u64>().map_err(|_| invalid_stat())?;
        Ok(ProcessRecord {
            identity: ProcessIdentity {
                pid,
                start_identity,
            },
            group: fields[2].parse::<i32>().map_err(|_| invalid_stat())?,
            zombie: fields[0] == "Z",
        })
    }

    fn invalid_stat() -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, "invalid /proc process stat")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn parses_comm_with_spaces_and_parentheses() {
            let stat = "42 (a tricky) name) S 7 42 42 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 9001 0";
            let record = parse_proc_stat(stat).expect("parse");
            assert_eq!(record.identity.pid, 42);
            assert_eq!(record.identity.start_identity, 9001);
        }
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;
    use std::os::unix::process::CommandExt;

    #[test]
    fn unreaped_leader_pins_identity_until_group_cleanup_and_final_wait() {
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "exit 7"]).process_group(0).spawn().expect("spawn");
        let id = ProcessIdentity::observe(child.id() as i32).expect("observe").expect("identity");
        record_test_group(id);
        wait_without_reaping(id.pid).expect("WNOWAIT");
        assert_eq!(ProcessIdentity::observe(id.pid).expect("zombie observation"), Some(id));
        assert_eq!(process_record(id.pid).expect("BSD/proc group").expect("pinned leader").group, id.pid);
        #[cfg(target_os = "linux")]
        assert_eq!(unsafe { libc::getpgid(id.pid) }, id.pid);
        let wrong = ProcessIdentity { start_identity: id.start_identity + 1, ..id };
        assert!(terminate_owned_group(wrong, TerminationPolicy::default()).is_err());
        assert_eq!(ProcessIdentity::observe(id.pid).expect("unchanged"), Some(id));
        terminate_owned_group(id, TerminationPolicy::default()).expect("group cleanup");
        assert_eq!(child.wait().expect("std Child still owns wait").code(), Some(7));
        assert!(group_is_gone(id.pid).expect("group gone"));
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::mem;

    const PROC_PIDTBSDINFO: i32 = 3;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct ProcBsdInfo {
        pbi_flags: u32,
        pbi_status: u32,
        pbi_xstatus: u32,
        pbi_pid: u32,
        pbi_ppid: u32,
        pbi_uid: libc::uid_t,
        pbi_gid: libc::gid_t,
        pbi_ruid: libc::uid_t,
        pbi_rgid: libc::gid_t,
        pbi_svuid: libc::uid_t,
        pbi_svgid: libc::gid_t,
        rfu_1: u32,
        pbi_comm: [u8; 16],
        pbi_name: [u8; 32],
        pbi_nfiles: u32,
        pbi_pgid: u32,
        pbi_pjobc: u32,
        e_tdev: u32,
        e_tpgid: u32,
        pbi_nice: i32,
        pbi_start_tvsec: u64,
        pbi_start_tvusec: u64,
    }

    unsafe extern "C" {
        fn proc_listpids(kind: u32, typeinfo: u32, buffer: *mut libc::c_void, size: i32) -> i32;
        fn proc_pidinfo(
            pid: i32,
            flavor: i32,
            arg: u64,
            buffer: *mut libc::c_void,
            buffersize: i32,
        ) -> i32;
    }

    pub(super) fn process_record(pid: i32) -> io::Result<Option<ProcessRecord>> {
        let mut info = ProcBsdInfo::default();
        let expected = mem::size_of::<ProcBsdInfo>() as i32;
        let read = unsafe {
            proc_pidinfo(
                pid,
                PROC_PIDTBSDINFO,
                // PROC_PIDTBSDINFO's public arg enables zombie lookup. Darwin
                // getpgid/arg=0 omit zombies, but WNOWAIT pins exactly one.
                1,
                (&mut info as *mut ProcBsdInfo).cast(),
                expected,
            )
        };
        if read == 0 {
            let error = io::Error::last_os_error();
            if matches!(
                error.raw_os_error(),
                Some(code) if code == libc::ESRCH || code == libc::ENOENT
            ) {
                return Ok(None);
            }
            return Err(error);
        }
        if read != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("proc_pidinfo returned {read} bytes, expected {expected}"),
            ));
        }
        Ok(Some(ProcessRecord {
            identity: ProcessIdentity {
                pid: info.pbi_pid as i32,
                start_identity: info
                    .pbi_start_tvsec
                    .saturating_mul(1_000_000)
                    .saturating_add(info.pbi_start_tvusec),
            },
            group: info.pbi_pgid as i32,
            zombie: info.pbi_status == 5, // SZOMB, sys/proc.h
        }))
    }

    pub(super) fn group_has_live_members(group: i32) -> io::Result<bool> {
        // PROC_PGRP_ONLY, libproc.h. Repeat on a full buffer so a concurrent
        // fork cannot silently truncate the ownership inventory.
        let mut capacity = 64usize;
        loop {
            let mut pids = vec![0i32; capacity];
            let bytes = unsafe { proc_listpids(2, group as u32, pids.as_mut_ptr().cast(), (capacity * 4) as i32) };
            // The unreaped leader must still be present. libproc returns zero
            // on errors too; unknown inventory must never release that pin.
            let Some(count) = inventory_count(bytes, capacity)? else {
                capacity = capacity.checked_mul(2).filter(|size| *size <= 1_048_576)
                    .ok_or_else(|| io::Error::other("process group inventory exceeded bound"))?;
                continue;
            };
            for pid in pids.into_iter().take(count).filter(|pid| *pid > 0) {
                if let Some(record) = process_record(pid)? {
                    if record.group == group && !record.zombie { return Ok(true); }
                }
            }
            return Ok(false);
        }
    }

    fn inventory_count(bytes: i32, capacity: usize) -> io::Result<Option<usize>> {
        if bytes <= 0 || bytes as usize % 4 != 0 || bytes as usize > capacity * 4 {
            return Err(io::Error::other("owned group inventory unavailable or truncated"));
        }
        if bytes as usize == capacity * 4 { return Ok(None); }
        Ok(Some(bytes as usize / 4))
    }

    #[cfg(test)]
    mod inventory_tests {
        use super::*;
        #[test]
        fn zero_error_and_partial_records_never_prove_empty() {
            assert!(inventory_count(0, 64).is_err());
            assert!(inventory_count(-1, 64).is_err());
            assert!(inventory_count(3, 64).is_err());
            assert!(inventory_count(260, 64).is_err());
            assert_eq!(inventory_count(256, 64).expect("full retries"), None);
            assert_eq!(inventory_count(4, 64).expect("one leader"), Some(1));
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod platform {
    use super::*;

    pub(super) fn process_record(_pid: i32) -> io::Result<Option<ProcessRecord>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "process identity is only implemented on Linux and macOS",
        ))
    }
    pub(super) fn group_has_live_members(_group: i32) -> io::Result<bool> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "process group inventory unsupported"))
    }
}
