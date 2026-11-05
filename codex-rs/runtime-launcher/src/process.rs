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
        Ok(Some(ProcessRecord {
            identity: ProcessIdentity {
                pid: info.pbi_pid as i32,
                start_identity: info
                    .pbi_start_tvsec
                    .saturating_mul(1_000_000)
                    .saturating_add(info.pbi_start_tvusec),
            },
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
