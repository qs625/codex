use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::path::PathBuf;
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

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessGroupRecord {
    pub leader: ProcessIdentity,
    pub pgid: i32,
}

impl ProcessGroupRecord {
    pub fn observe(leader_pid: i32) -> io::Result<Option<Self>> {
        Ok(process_record(leader_pid)?.map(|record| Self {
            leader: record.identity,
            pgid: record.pgid,
        }))
    }

    pub fn require_dedicated(self) -> Result<Self, ProcessCleanupError> {
        if self.pgid != self.leader.pid {
            return Err(ProcessCleanupError::Blocked(format!(
                "process {} joined pgid {} instead of leading a dedicated process group",
                self.leader.pid, self.pgid
            )));
        }
        Ok(self)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRecord {
    pub identity: ProcessIdentity,
    pub parent_pid: i32,
    pub pgid: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable: Option<PathBuf>,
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CooperativeCleanupEvidence {
    pub term_was_sent: bool,
    pub kill_was_sent: bool,
    pub observed_exited: BTreeSet<ProcessIdentity>,
}

#[derive(Debug)]
pub enum ProcessCleanupError {
    Io(io::Error),
    Blocked(String),
    TimedOut(String),
    Unsupported(String),
}

impl fmt::Display for ProcessCleanupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Blocked(message) => write!(formatter, "process cleanup blocked: {message}"),
            Self::TimedOut(message) => write!(formatter, "process cleanup timed out: {message}"),
            Self::Unsupported(message) => {
                write!(
                    formatter,
                    "cooperative process cleanup is unsupported: {message}"
                )
            }
        }
    }
}

impl std::error::Error for ProcessCleanupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Blocked(_) | Self::TimedOut(_) | Self::Unsupported(_) => None,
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
) -> Result<CooperativeCleanupEvidence, ProcessCleanupError> {
    let term_was_sent = signal_identity(target, libc::SIGTERM)?;
    if wait_for_identity_exit(target, policy.term_timeout, policy.poll_interval)? {
        return Ok(CooperativeCleanupEvidence {
            term_was_sent,
            kill_was_sent: false,
            observed_exited: BTreeSet::from([target]),
        });
    }
    let kill_was_sent = signal_identity(target, libc::SIGKILL)?;
    if wait_for_identity_exit(target, policy.kill_timeout, policy.poll_interval)? {
        return Ok(CooperativeCleanupEvidence {
            term_was_sent,
            kill_was_sent,
            observed_exited: BTreeSet::from([target]),
        });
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

fn signal_group(pgid: i32, signal: i32) -> io::Result<bool> {
    if pgid <= 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid process group id {pgid}"),
        ));
    }
    let result = unsafe { libc::killpg(pgid, signal) };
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

pub fn process_group_exists(pgid: i32) -> io::Result<bool> {
    signal_group(pgid, 0)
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

pub fn signal_identity_if_exact(
    identity: ProcessIdentity,
    signal: i32,
) -> Result<bool, ProcessCleanupError> {
    Ok(signal_identity(identity, signal)?)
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
        let mut record = parse_proc_stat(&stat)?;
        record.executable = match fs::read_link(format!("/proc/{pid}/exe")) {
            Ok(path) => Some(path),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                ) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        Ok(Some(record))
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
        let parent_pid = fields[1].parse::<i32>().map_err(|_| invalid_stat())?;
        let pgid = fields[2].parse::<i32>().map_err(|_| invalid_stat())?;
        let start_identity = fields[19].parse::<u64>().map_err(|_| invalid_stat())?;
        Ok(ProcessRecord {
            identity: ProcessIdentity {
                pid,
                start_identity,
            },
            parent_pid,
            pgid,
            executable: None,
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
            assert_eq!(record.parent_pid, 7);
            assert_eq!(record.pgid, 42);
            assert_eq!(record.identity.start_identity, 9001);
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::mem;
    use std::os::unix::ffi::OsStringExt;

    const PROC_PIDTBSDINFO: i32 = 3;
    const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;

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
        fn proc_pidinfo(
            pid: i32,
            flavor: i32,
            arg: u64,
            buffer: *mut libc::c_void,
            buffersize: i32,
        ) -> i32;
        fn proc_pidpath(pid: i32, buffer: *mut libc::c_void, buffersize: u32) -> i32;
    }

    pub(super) fn process_record(pid: i32) -> io::Result<Option<ProcessRecord>> {
        let mut info = ProcBsdInfo::default();
        let expected = mem::size_of::<ProcBsdInfo>() as i32;
        let read = unsafe {
            proc_pidinfo(
                pid,
                PROC_PIDTBSDINFO,
                0,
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
        let mut path = vec![0_u8; PROC_PIDPATHINFO_MAXSIZE];
        let path_length = unsafe {
            proc_pidpath(
                pid,
                path.as_mut_ptr().cast(),
                PROC_PIDPATHINFO_MAXSIZE as u32,
            )
        };
        let executable = if path_length > 0 {
            path.truncate(path_length as usize);
            Some(PathBuf::from(std::ffi::OsString::from_vec(path)))
        } else {
            None
        };
        Ok(Some(ProcessRecord {
            identity: ProcessIdentity {
                pid: info.pbi_pid as i32,
                start_identity: info
                    .pbi_start_tvsec
                    .saturating_mul(1_000_000)
                    .saturating_add(info.pbi_start_tvusec),
            },
            parent_pid: info.pbi_ppid as i32,
            pgid: info.pbi_pgid as i32,
            executable,
        }))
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

}
