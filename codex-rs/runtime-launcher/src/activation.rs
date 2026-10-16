use crate::LauncherError;
use crate::Result;
use crate::control::PayloadRegistration;
use serde::Deserialize;
use serde::Serialize;
use sha2::Digest;
use std::fs::File;
use std::io::ErrorKind;
use std::io::Read;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

const PROTOCOL_VERSION: u32 = 1;
const MAX_FRAME_BYTES: usize = 16 * 1024;
const AUTHENTICATION_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default)]
pub struct ActivationRequests {
    state: Arc<ActivationRequestState>,
}

#[derive(Debug, Default)]
struct ActivationRequestState {
    next_sequence: AtomicU64,
    pending_sequence: AtomicU64,
}

impl ActivationRequests {
    pub fn request_activation(&self) -> u64 {
        let sequence = self.state.next_sequence.fetch_add(1, Ordering::AcqRel) + 1;
        self.state
            .pending_sequence
            .fetch_max(sequence, Ordering::AcqRel);
        sequence
    }

    fn take_latest(&self) -> Option<u64> {
        let sequence = self.state.pending_sequence.swap(0, Ordering::AcqRel);
        (sequence != 0).then_some(sequence)
    }

    fn restore(&self, sequence: u64) {
        self.state
            .pending_sequence
            .fetch_max(sequence, Ordering::AcqRel);
    }

    #[cfg(test)]
    fn pending_sequence(&self) -> Option<u64> {
        let sequence = self.state.pending_sequence.load(Ordering::Acquire);
        (sequence != 0).then_some(sequence)
    }
}

#[derive(Debug)]
pub(crate) struct GenerationActivation {
    listener: UnixListener,
    socket_path: PathBuf,
    token: String,
    release_id: String,
    launch_instance_id: String,
    spawn_attempt_id: String,
    requests: ActivationRequests,
    client: Option<ActivationClient>,
}

#[derive(Debug)]
struct ActivationClient {
    stream: UnixStream,
    buffer: Vec<u8>,
    authenticated: bool,
    ready: bool,
    in_flight: Option<u64>,
    peer_pid: Option<i32>,
    accepted_at: Instant,
}

#[derive(Debug, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type",
    deny_unknown_fields
)]
enum PayloadMessage {
    Hello {
        version: u32,
        release_id: String,
        launch_instance_id: String,
        spawn_attempt_id: String,
        pid: i32,
        token: String,
    },
    Ready,
    Activated {
        sequence: u64,
    },
}

#[derive(Debug, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type"
)]
enum LauncherMessage<'a> {
    Accepted {
        version: u32,
    },
    Activate {
        sequence: u64,
        release_id: &'a str,
        launch_instance_id: &'a str,
        spawn_attempt_id: &'a str,
    },
}

impl GenerationActivation {
    pub(crate) fn bind(
        root: &Path,
        release_id: &str,
        launch_instance_id: &str,
        spawn_attempt_id: &str,
        requests: ActivationRequests,
    ) -> Result<Self> {
        std::fs::create_dir_all(root)
            .map_err(|error| crate::io_error(format!("create {}", root.display()), error))?;
        let token = random_token()?;
        let socket_path = activation_socket_path(root, &token);
        let listener = UnixListener::bind(&socket_path).map_err(|error| {
            crate::io_error(
                format!("bind Runtime activation socket {}", socket_path.display()),
                error,
            )
        })?;
        std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600)).map_err(
            |error| {
                crate::io_error(
                    format!("secure Runtime activation socket {}", socket_path.display()),
                    error,
                )
            },
        )?;
        listener.set_nonblocking(true).map_err(|error| {
            crate::io_error(
                format!(
                    "configure Runtime activation socket {}",
                    socket_path.display()
                ),
                error,
            )
        })?;
        Ok(Self {
            listener,
            socket_path,
            token,
            release_id: release_id.to_string(),
            launch_instance_id: launch_instance_id.to_string(),
            spawn_attempt_id: spawn_attempt_id.to_string(),
            requests,
            client: None,
        })
    }

    pub(crate) fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    pub(crate) fn poll(
        &mut self,
        registration: &PayloadRegistration,
        is_current_generation: bool,
    ) -> Result<()> {
        self.accept_client(registration)?;
        let Some(mut client) = self.client.take() else {
            return Ok(());
        };
        let result = self.poll_client(&mut client, registration, is_current_generation);
        match result {
            Ok(ClientState::Keep)
                if client.authenticated
                    || client.accepted_at.elapsed() < AUTHENTICATION_TIMEOUT =>
            {
                self.client = Some(client);
            }
            Ok(ClientState::Keep) => {}
            Ok(ClientState::Disconnect) => {
                if let Some(sequence) = client.in_flight.take() {
                    self.requests.restore(sequence);
                }
            }
            Err(error) => {
                if let Some(sequence) = client.in_flight.take() {
                    self.requests.restore(sequence);
                }
                return Err(error);
            }
        }
        Ok(())
    }

    fn accept_client(&mut self, registration: &PayloadRegistration) -> Result<()> {
        if self.client.is_some() {
            return Ok(());
        }
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let peer_pid = peer_pid(&stream).map_err(|error| {
                        crate::io_error("inspect Runtime activation client identity", error)
                    })?;
                    if peer_pid.is_some_and(|peer_pid| peer_pid != registration.payload.pid) {
                        continue;
                    }
                    stream.set_nonblocking(true).map_err(|error| {
                        crate::io_error("configure Runtime activation client", error)
                    })?;
                    self.client = Some(ActivationClient {
                        stream,
                        buffer: Vec::new(),
                        authenticated: false,
                        ready: false,
                        in_flight: None,
                        peer_pid,
                        accepted_at: Instant::now(),
                    });
                    return Ok(());
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(error) => {
                    return Err(crate::io_error("accept Runtime activation client", error));
                }
            }
        }
    }

    fn poll_client(
        &self,
        client: &mut ActivationClient,
        registration: &PayloadRegistration,
        is_current_generation: bool,
    ) -> Result<ClientState> {
        let mut chunk = [0_u8; 4096];
        loop {
            match client.stream.read(&mut chunk) {
                Ok(0) => return Ok(ClientState::Disconnect),
                Ok(count) => {
                    client.buffer.extend_from_slice(&chunk[..count]);
                    if client.buffer.len() > MAX_FRAME_BYTES {
                        return Ok(ClientState::Disconnect);
                    }
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::BrokenPipe
                            | ErrorKind::ConnectionAborted
                            | ErrorKind::ConnectionReset
                    ) =>
                {
                    return Ok(ClientState::Disconnect);
                }
                Err(error) => {
                    return Err(crate::io_error("read Runtime activation client", error));
                }
            }
        }

        while let Some(newline) = client.buffer.iter().position(|byte| *byte == b'\n') {
            let frame = client.buffer.drain(..=newline).collect::<Vec<_>>();
            let message = match serde_json::from_slice::<PayloadMessage>(&frame[..newline]) {
                Ok(message) => message,
                Err(_) => return Ok(ClientState::Disconnect),
            };
            match message {
                PayloadMessage::Hello {
                    version,
                    release_id,
                    launch_instance_id,
                    spawn_attempt_id,
                    pid,
                    token,
                } if !client.authenticated
                    && version == PROTOCOL_VERSION
                    && release_id == self.release_id
                    && launch_instance_id == self.launch_instance_id
                    && spawn_attempt_id == self.spawn_attempt_id
                    && pid == registration.payload.pid
                    && client
                        .peer_pid
                        .is_none_or(|peer_pid| peer_pid == registration.payload.pid)
                    && token == self.token
                    && registration.release_id == self.release_id
                    && registration.launch_instance_id == self.launch_instance_id
                    && registration.spawn_attempt_id == self.spawn_attempt_id =>
                {
                    write_message(
                        &mut client.stream,
                        &LauncherMessage::Accepted {
                            version: PROTOCOL_VERSION,
                        },
                    )?;
                    client.authenticated = true;
                }
                PayloadMessage::Ready if client.authenticated => {
                    client.ready = true;
                }
                PayloadMessage::Activated { sequence }
                    if client.authenticated && client.in_flight == Some(sequence) =>
                {
                    client.in_flight = None;
                }
                _ => return Ok(ClientState::Disconnect),
            }
        }

        if client.ready && client.in_flight.is_none() && is_current_generation {
            if let Some(sequence) = self.requests.take_latest() {
                let message = LauncherMessage::Activate {
                    sequence,
                    release_id: &self.release_id,
                    launch_instance_id: &self.launch_instance_id,
                    spawn_attempt_id: &self.spawn_attempt_id,
                };
                if let Err(error) = write_message(&mut client.stream, &message) {
                    self.requests.restore(sequence);
                    if let LauncherError::Io { source, .. } = &error {
                        if matches!(
                            source.kind(),
                            ErrorKind::BrokenPipe
                                | ErrorKind::ConnectionAborted
                                | ErrorKind::ConnectionReset
                                | ErrorKind::WouldBlock
                        ) {
                            return Ok(ClientState::Disconnect);
                        }
                    }
                    return Err(error);
                }
                client.in_flight = Some(sequence);
            }
        }
        Ok(ClientState::Keep)
    }
}

impl Drop for GenerationActivation {
    fn drop(&mut self) {
        if let Some(sequence) = self
            .client
            .as_mut()
            .and_then(|client| client.in_flight.take())
        {
            self.requests.restore(sequence);
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ClientState {
    Keep,
    Disconnect,
}

fn write_message(stream: &mut UnixStream, message: &LauncherMessage<'_>) -> Result<()> {
    let mut encoded = serde_json::to_vec(message)
        .map_err(|error| crate::json_error("serialize Runtime activation message", error))?;
    encoded.push(b'\n');
    stream
        .write_all(&encoded)
        .map_err(|error| crate::io_error("write Runtime activation client", error))
}

fn activation_socket_path(root: &Path, token: &str) -> PathBuf {
    root.join(format!("activate-{}.sock", &token[..16]))
}

fn random_token() -> Result<String> {
    let mut bytes = [0_u8; 32];
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|error| crate::io_error("read Runtime activation nonce", error))?;
    Ok(format!("{:x}", sha2::Sha256::digest(bytes)))
}

#[cfg(target_os = "macos")]
fn peer_pid(stream: &UnixStream) -> std::io::Result<Option<i32>> {
    let mut pid: libc::pid_t = 0;
    let mut length = std::mem::size_of_val(&pid) as libc::socklen_t;
    // SAFETY: `pid` and `length` are valid writable buffers for LOCAL_PEERPID.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            std::ptr::addr_of_mut!(pid).cast(),
            std::ptr::addr_of_mut!(length),
        )
    };
    if result == 0 {
        Ok(Some(pid))
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn peer_pid(stream: &UnixStream) -> std::io::Result<Option<i32>> {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of_val(&credentials) as libc::socklen_t;
    // SAFETY: `credentials` and `length` are valid writable buffers for SO_PEERCRED.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            std::ptr::addr_of_mut!(credentials).cast(),
            std::ptr::addr_of_mut!(length),
        )
    };
    if result == 0 {
        Ok(Some(credentials.pid))
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
fn peer_pid(_stream: &UnixStream) -> std::io::Result<Option<i32>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::ProcessGroupRecord;
    use crate::process::ProcessIdentity;
    use std::io::BufRead;
    use std::io::BufReader;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    #[test]
    fn activation_requests_coalesce_to_latest_sequence() {
        let requests = ActivationRequests::default();
        assert_eq!(requests.request_activation(), 1);
        assert_eq!(requests.request_activation(), 2);
        assert_eq!(requests.pending_sequence(), Some(2));
        assert_eq!(requests.take_latest(), Some(2));
        assert_eq!(requests.pending_sequence(), None);
    }

    #[test]
    fn failed_delivery_restores_pending_activation_without_clobbering_newer_request() {
        let requests = ActivationRequests::default();
        let first = requests.request_activation();
        assert_eq!(requests.take_latest(), Some(first));
        let newer = requests.request_activation();
        requests.restore(first);
        assert_eq!(requests.pending_sequence(), Some(newer));
    }

    #[test]
    fn socket_name_is_bounded_and_generation_capability_is_not_durable_state() {
        let path = activation_socket_path(Path::new("/tmp/runtime-launcher"), &"a".repeat(64));
        assert_eq!(
            path,
            PathBuf::from("/tmp/runtime-launcher/activate-aaaaaaaaaaaaaaaa.sock")
        );
    }

    #[test]
    fn generation_ready_withholds_pending_activation_until_generation_is_current() {
        let temp = tempfile::tempdir().expect("tempdir");
        let requests = ActivationRequests::default();
        requests.request_activation();
        let mut activation = GenerationActivation::bind(
            temp.path(),
            "release-1",
            "launch-1",
            "spawn-1",
            requests.clone(),
        )
        .expect("bind");
        let mut client = UnixStream::connect(activation.socket_path()).expect("connect");
        client
            .set_read_timeout(Some(Duration::from_secs(1)))
            .expect("read timeout");
        writeln!(
            client,
            "{}",
            serde_json::json!({
                "type": "hello",
                "version": 1,
                "releaseId": "release-1",
                "launchInstanceId": "launch-1",
                "spawnAttemptId": "spawn-1",
                "pid": std::process::id(),
                "token": activation.token(),
            })
        )
        .expect("hello");
        writeln!(client, "{}", serde_json::json!({"type": "ready"})).expect("ready");

        let registration = registration();
        activation
            .poll(&registration, false)
            .expect("poll pending generation");
        assert_eq!(requests.pending_sequence(), Some(1));
        let mut reader = BufReader::new(client.try_clone().expect("clone"));
        let mut accepted = String::new();
        reader.read_line(&mut accepted).expect("accepted");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&accepted).expect("accepted json")["type"],
            "accepted"
        );

        activation
            .poll(&registration, true)
            .expect("poll current generation");
        let mut activate = String::new();
        reader.read_line(&mut activate).expect("activate");
        let activate = serde_json::from_str::<serde_json::Value>(&activate).expect("activate json");
        assert_eq!(
            activate,
            serde_json::json!({
                "type": "activate",
                "sequence": 1,
                "releaseId": "release-1",
                "launchInstanceId": "launch-1",
                "spawnAttemptId": "spawn-1",
            })
        );
        assert_eq!(requests.pending_sequence(), None);
    }

    #[test]
    fn stale_generation_registration_is_rejected_without_consuming_pending_activation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let requests = ActivationRequests::default();
        requests.request_activation();
        let mut activation = GenerationActivation::bind(
            temp.path(),
            "release-1",
            "launch-1",
            "spawn-1",
            requests.clone(),
        )
        .expect("bind");
        let mut client = UnixStream::connect(activation.socket_path()).expect("connect");
        writeln!(
            client,
            "{}",
            serde_json::json!({
                "type": "hello",
                "version": 1,
                "releaseId": "release-stale",
                "launchInstanceId": "launch-1",
                "spawnAttemptId": "spawn-1",
                "pid": std::process::id(),
                "token": activation.token(),
            })
        )
        .expect("hello");
        activation
            .poll(&registration(), true)
            .expect("reject stale client");
        assert_eq!(requests.pending_sequence(), Some(1));
        assert!(activation.client.is_none());
    }

    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "android"))]
    #[test]
    fn mismatched_peer_pid_is_rejected_before_it_can_occupy_the_client_slot() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut activation = GenerationActivation::bind(
            temp.path(),
            "release-1",
            "launch-1",
            "spawn-1",
            ActivationRequests::default(),
        )
        .expect("bind");
        let _mismatched = UnixStream::connect(activation.socket_path()).expect("connect mismatch");
        let mut mismatched_registration = registration();
        mismatched_registration.payload.pid += 1;
        activation
            .poll(&mismatched_registration, true)
            .expect("reject mismatched peer");
        assert!(activation.client.is_none());

        let mut legitimate = UnixStream::connect(activation.socket_path()).expect("connect valid");
        write_hello(&mut legitimate, &activation, "release-1");
        activation
            .poll(&registration(), true)
            .expect("accept legitimate peer");
        assert!(
            activation
                .client
                .as_ref()
                .is_some_and(|client| client.authenticated)
        );
    }

    #[test]
    fn silent_unauthenticated_client_expires_and_releases_the_slot() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut activation = GenerationActivation::bind(
            temp.path(),
            "release-1",
            "launch-1",
            "spawn-1",
            ActivationRequests::default(),
        )
        .expect("bind");
        let _silent = UnixStream::connect(activation.socket_path()).expect("connect silent");
        activation
            .poll(&registration(), true)
            .expect("accept silent client");
        activation.client.as_mut().expect("client").accepted_at =
            Instant::now() - AUTHENTICATION_TIMEOUT;

        let mut legitimate = UnixStream::connect(activation.socket_path()).expect("connect valid");
        write_hello(&mut legitimate, &activation, "release-1");
        activation
            .poll(&registration(), true)
            .expect("expire silent");
        activation
            .poll(&registration(), true)
            .expect("accept valid");
        assert!(
            activation
                .client
                .as_ref()
                .is_some_and(|client| client.authenticated)
        );
    }

    #[test]
    fn complete_hello_is_processed_before_authentication_deadline_expiry() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut activation = GenerationActivation::bind(
            temp.path(),
            "release-1",
            "launch-1",
            "spawn-1",
            ActivationRequests::default(),
        )
        .expect("bind");
        let mut client = UnixStream::connect(activation.socket_path()).expect("connect");
        activation
            .poll(&registration(), true)
            .expect("accept client");
        activation.client.as_mut().expect("client").accepted_at =
            Instant::now() - AUTHENTICATION_TIMEOUT;
        write_hello(&mut client, &activation, "release-1");
        activation
            .poll(&registration(), true)
            .expect("process buffered hello");
        assert!(
            activation
                .client
                .as_ref()
                .is_some_and(|client| client.authenticated)
        );
    }

    #[test]
    fn disconnect_before_ack_restores_in_flight_without_overwriting_newer_sequence() {
        let temp = tempfile::tempdir().expect("tempdir");
        let requests = ActivationRequests::default();
        requests.request_activation();
        let mut activation = GenerationActivation::bind(
            temp.path(),
            "release-1",
            "launch-1",
            "spawn-1",
            requests.clone(),
        )
        .expect("bind");
        let mut client = UnixStream::connect(activation.socket_path()).expect("connect");
        write_hello(&mut client, &activation, "release-1");
        writeln!(client, "{}", serde_json::json!({"type": "ready"})).expect("ready");
        activation
            .poll(&registration(), true)
            .expect("send activation");
        assert_eq!(
            activation
                .client
                .as_ref()
                .and_then(|client| client.in_flight),
            Some(1)
        );
        assert_eq!(requests.request_activation(), 2);
        drop(client);
        activation
            .poll(&registration(), true)
            .expect("observe disconnect");
        assert_eq!(requests.pending_sequence(), Some(2));
    }

    #[test]
    fn dropping_generation_restores_unacknowledged_in_flight_activation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let requests = ActivationRequests::default();
        requests.request_activation();
        {
            let mut activation = GenerationActivation::bind(
                temp.path(),
                "release-1",
                "launch-1",
                "spawn-1",
                requests.clone(),
            )
            .expect("bind");
            let mut client = UnixStream::connect(activation.socket_path()).expect("connect");
            write_hello(&mut client, &activation, "release-1");
            writeln!(client, "{}", serde_json::json!({"type": "ready"})).expect("ready");
            activation
                .poll(&registration(), true)
                .expect("send activation");
            assert_eq!(requests.pending_sequence(), None);
            assert_eq!(
                activation
                    .client
                    .as_ref()
                    .and_then(|client| client.in_flight),
                Some(1)
            );
        }
        assert_eq!(requests.pending_sequence(), Some(1));
    }

    #[test]
    fn pending_activation_moves_to_the_next_authoritative_generation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let requests = ActivationRequests::default();
        requests.request_activation();
        {
            let mut old = GenerationActivation::bind(
                temp.path(),
                "release-1",
                "launch-1",
                "spawn-1",
                requests.clone(),
            )
            .expect("bind old");
            let mut old_client = UnixStream::connect(old.socket_path()).expect("connect old");
            write_hello(&mut old_client, &old, "release-1");
            writeln!(old_client, "{}", serde_json::json!({"type": "ready"})).expect("ready");
            old.poll(&registration(), false).expect("poll old");
            assert_eq!(requests.pending_sequence(), Some(1));
        }

        let mut next = GenerationActivation::bind(
            temp.path(),
            "release-2",
            "launch-2",
            "spawn-2",
            requests.clone(),
        )
        .expect("bind next");
        let mut next_client = UnixStream::connect(next.socket_path()).expect("connect next");
        writeln!(
            next_client,
            "{}",
            serde_json::json!({
                "type": "hello",
                "version": 1,
                "releaseId": "release-2",
                "launchInstanceId": "launch-2",
                "spawnAttemptId": "spawn-2",
                "pid": std::process::id(),
                "token": next.token(),
            })
        )
        .expect("hello next");
        writeln!(next_client, "{}", serde_json::json!({"type": "ready"})).expect("ready next");
        let mut next_registration = registration();
        next_registration.release_id = "release-2".to_string();
        next_registration.launch_instance_id = "launch-2".to_string();
        next_registration.spawn_attempt_id = "spawn-2".to_string();
        next.poll(&next_registration, true).expect("poll next");
        next_client
            .set_read_timeout(Some(Duration::from_secs(1)))
            .expect("read timeout");
        let mut reader = BufReader::new(next_client);
        let mut accepted = String::new();
        reader.read_line(&mut accepted).expect("accepted");
        let mut activate = String::new();
        reader.read_line(&mut activate).expect("activate");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&activate).expect("activate json")["type"],
            "activate"
        );
        assert_eq!(requests.pending_sequence(), None);
    }

    fn write_hello(client: &mut UnixStream, activation: &GenerationActivation, release_id: &str) {
        writeln!(
            client,
            "{}",
            serde_json::json!({
                "type": "hello",
                "version": 1,
                "releaseId": release_id,
                "launchInstanceId": "launch-1",
                "spawnAttemptId": "spawn-1",
                "pid": std::process::id(),
                "token": activation.token(),
            })
        )
        .expect("hello");
    }

    fn registration() -> PayloadRegistration {
        let payload = ProcessIdentity {
            pid: i32::try_from(std::process::id()).expect("test pid"),
            start_identity: 100,
        };
        PayloadRegistration {
            release_id: "release-1".to_string(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            payload,
            process_group: ProcessGroupRecord {
                leader: payload,
                pgid: payload.pid,
            },
        }
    }
}
