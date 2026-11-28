//! Process-group helpers shared by pipe/pty and shell command execution.
//!
//! This module centralizes the OS-specific pieces that ensure a spawned
//! command can be cleaned up reliably:
//! - `set_process_group` is called in `pre_exec` so the child starts its own
//!   process group.
//! - `detach_from_tty` starts a new session so non-interactive children do not
//!   inherit the controlling TTY.
//! - `kill_process_group_by_pid` targets the whole group (children/grandchildren)
//! - `kill_process_group` targets a known process group ID directly
//!   instead of a single PID.
//! - `set_parent_death_signal` (Linux only) arranges for the child to receive a
//!   `SIGTERM` when the parent exits, and re-checks the parent PID to avoid
//!   races during fork/exec.
//!
//! On non-Unix platforms these helpers are no-ops.

use std::io;

use tokio::process::Child;

#[cfg(target_os = "linux")]
/// Capture the current process ID for a later parent-death-signal check.
pub fn current_pid_for_parent_death_signal() -> libc::pid_t {
    unsafe { libc::getpid() }
}

#[cfg(target_os = "linux")]
/// Ensure the child receives SIGTERM when the original parent dies.
///
/// This should run in `pre_exec` and uses `parent_pid` captured before spawn to
/// avoid a race where the parent exits between fork and exec.
pub fn set_parent_death_signal(parent_pid: libc::pid_t) -> io::Result<()> {
    if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) } == -1 {
        return Err(io::Error::last_os_error());
    }

    if unsafe { libc::getppid() } != parent_pid {
        unsafe {
            libc::raise(libc::SIGTERM);
        }
    }

    Ok(())
}

#[cfg(not(target_os = "linux"))]
/// No-op on non-Linux platforms.
pub fn set_parent_death_signal(_parent_pid: i32) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
/// Detach from the controlling TTY by starting a new session.
pub fn detach_from_tty() -> io::Result<()> {
    let result = unsafe { libc::setsid() };
    if result == -1 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EPERM) {
            return set_process_group();
        }
        return Err(err);
    }
    Ok(())
}

#[cfg(not(unix))]
/// No-op on non-Unix platforms.
pub fn detach_from_tty() -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
/// Put the calling process into its own process group.
///
/// Intended for use in `pre_exec` so the child becomes the group leader.
pub fn set_process_group() -> io::Result<()> {
    let result = unsafe { libc::setpgid(0, 0) };
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(unix))]
/// No-op on non-Unix platforms.
pub fn set_process_group() -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
/// Whether `error` means the target process group is already gone.
///
/// `killpg`/`getpgid` report a vanished group as either `ENOENT` (mapped to
/// [`std::io::ErrorKind::NotFound`]) or `ESRCH` (which Rust maps to
/// [`std::io::ErrorKind::Uncategorized`], os error 3). Both mean "nothing left
/// to signal", which is success for a best-effort kill. Treating only
/// `NotFound` as success made the SIGTERM→SIGKILL escalation log a spurious
/// "Failed to kill MCP process group" warning whenever the child exited during
/// the grace period before the SIGKILL was delivered.
fn process_group_already_gone(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOENT) | Some(libc::ESRCH))
}

#[cfg(unix)]
/// Kill the process group for the given PID (best-effort).
///
/// This resolves the PGID for `pid` and sends SIGKILL to the whole group.
pub fn kill_process_group_by_pid(pid: u32) -> io::Result<()> {
    let pid = pid as libc::pid_t;
    let pgid = unsafe { libc::getpgid(pid) };
    if pgid == -1 {
        let err = io::Error::last_os_error();
        if !process_group_already_gone(&err) {
            return Err(err);
        }
        return Ok(());
    }

    let result = unsafe { libc::killpg(pgid, libc::SIGKILL) };
    if result == -1 {
        let err = io::Error::last_os_error();
        if !process_group_already_gone(&err) {
            return Err(err);
        }
    }

    Ok(())
}

#[cfg(not(unix))]
/// No-op on non-Unix platforms.
pub fn kill_process_group_by_pid(_pid: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
/// Send SIGTERM to a specific process group ID (best-effort).
///
/// Returns `Ok(true)` when SIGTERM was delivered to an existing group and
/// `Ok(false)` when the group no longer exists.
pub fn terminate_process_group(process_group_id: u32) -> io::Result<bool> {
    let pgid = process_group_id as libc::pid_t;
    let result = unsafe { libc::killpg(pgid, libc::SIGTERM) };
    if result == -1 {
        let err = io::Error::last_os_error();
        if process_group_already_gone(&err) {
            return Ok(false);
        }
        return Err(err);
    }

    Ok(true)
}

#[cfg(not(unix))]
/// No-op on non-Unix platforms.
pub fn terminate_process_group(_process_group_id: u32) -> io::Result<bool> {
    Ok(false)
}

#[cfg(unix)]
/// Kill a specific process group ID (best-effort).
pub fn kill_process_group(process_group_id: u32) -> io::Result<()> {
    let pgid = process_group_id as libc::pid_t;
    let result = unsafe { libc::killpg(pgid, libc::SIGKILL) };
    if result == -1 {
        let err = io::Error::last_os_error();
        if !process_group_already_gone(&err) {
            return Err(err);
        }
    }

    Ok(())
}

#[cfg(not(unix))]
/// No-op on non-Unix platforms.
pub fn kill_process_group(_process_group_id: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
/// Kill the process group for a tokio child (best-effort).
pub fn kill_child_process_group(child: &mut Child) -> io::Result<()> {
    if let Some(pid) = child.id() {
        return kill_process_group_by_pid(pid);
    }

    Ok(())
}

#[cfg(not(unix))]
/// No-op on non-Unix platforms.
pub fn kill_child_process_group(_child: &mut Child) -> io::Result<()> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn already_gone_treats_enoent_and_esrch_as_gone() {
        assert!(process_group_already_gone(&io::Error::from_raw_os_error(
            libc::ENOENT
        )));
        assert!(process_group_already_gone(&io::Error::from_raw_os_error(
            libc::ESRCH
        )));
        // A real failure (e.g. EPERM) must still surface.
        assert!(!process_group_already_gone(&io::Error::from_raw_os_error(
            libc::EPERM
        )));
    }

    #[test]
    fn killing_a_vanished_group_is_ok() {
        // Spawn a short-lived child as its own group leader (`process_group(0)`
        // makes the PGID equal to the child's PID), reap it, then try to signal
        // the now-dead group. This guarantees the PGID we target is the child's
        // own group, so a vanished-group ESRCH cannot hit an unrelated group.
        //
        // `wait()` reaps the child, so no zombie member remains; the process
        // group therefore ceases to exist and `killpg` returns ESRCH
        // deterministically on every Unix (Darwin only returns EPERM when
        // *unreaped* zombies are the sole members — see
        // `runtime-launcher/src/process.rs`).
        use std::os::unix::process::CommandExt;
        let mut child = std::process::Command::new("/bin/sh")
            .process_group(0)
            .arg("-c")
            .arg("exit 0")
            .spawn()
            .expect("spawn short-lived child");
        let pgid = child.id();
        let _ = child.wait();
        // Give the OS a moment to fully tear down the group.
        std::thread::sleep(std::time::Duration::from_millis(50));
        // Must not error even though the group is already gone.
        kill_process_group(pgid).expect("killing a vanished group must be Ok");
        assert!(
            matches!(terminate_process_group(pgid), Ok(false)),
            "terminating a vanished group reports it no longer exists"
        );
    }
}
