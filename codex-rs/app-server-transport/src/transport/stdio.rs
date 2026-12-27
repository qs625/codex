use super::ConnectionOrigin;
use super::TransportEvent;
use super::forward_incoming_message;
use super::next_connection_id;
use super::serialize_outgoing_message;
use crate::outgoing_message::QueuedOutgoingMessage;
use app_server_protocol::InitializeParams;
use app_server_protocol::JSONRPCMessage;
use app_server_protocol::JSONRPCRequest;
use std::io::BufRead;
use std::io::ErrorKind;
use std::io::Result as IoResult;
use std::io::Write;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::debug;
use tracing::error;
use tracing::info;

/// Allow a short burst of transcript deltas before the local writer applies
/// backpressure. The queue stays bounded; it only keeps a healthy reader from
/// tripping the old 128-message limit during concurrent turn output.
const STDIO_OUTBOUND_CHANNEL_CAPACITY: usize = 2048;

pub async fn start_stdio_connection(
    transport_event_tx: mpsc::Sender<TransportEvent>,
    stdio_handles: &mut Vec<JoinHandle<()>>,
    initialize_client_name_tx: oneshot::Sender<String>,
) -> IoResult<()> {
    let connection_id = next_connection_id();
    let (writer_tx, mut writer_rx) =
        mpsc::channel::<QueuedOutgoingMessage>(STDIO_OUTBOUND_CHANNEL_CAPACITY);
    let writer_tx_for_reader = writer_tx.clone();
    let disconnect_token = CancellationToken::new();
    transport_event_tx
        .send(TransportEvent::ConnectionOpened {
            connection_id,
            origin: ConnectionOrigin::Stdio,
            writer: writer_tx,
            disconnect_sender: Some(disconnect_token.clone()),
        })
        .await
        .map_err(|_| std::io::Error::new(ErrorKind::BrokenPipe, "processor unavailable"))?;

    let (stdin_tx, mut stdin_rx) = mpsc::channel(/*buffer*/ 1);
    std::thread::Builder::new()
        .name("app-server-stdin".to_string())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                if stdin_tx.blocking_send(line).is_err() {
                    break;
                }
            }
        })?;

    let (stdout_tx, mut stdout_rx) =
        mpsc::channel::<(String, oneshot::Sender<()>)>(/*buffer*/ 1);
    std::thread::Builder::new()
        .name("app-server-stdout".to_string())
        .spawn(move || {
            let mut stdout = std::io::stdout().lock();
            while let Some((json, written_tx)) = stdout_rx.blocking_recv() {
                if written_tx.is_closed() {
                    continue;
                }
                if let Err(err) = stdout.write_all(json.as_bytes()) {
                    error!("Failed to write to stdout: {err}");
                    break;
                }
                if let Err(err) = stdout.flush() {
                    error!("Failed to flush stdout: {err}");
                    break;
                }
                let _ = written_tx.send(());
            }
        })?;

    let transport_event_tx_for_reader = transport_event_tx.clone();
    let reader_disconnect_token = disconnect_token.clone();
    stdio_handles.push(tokio::spawn(async move {
        let mut initialize_client_name_tx = Some(initialize_client_name_tx);

        loop {
            let line = tokio::select! {
                biased;
                _ = reader_disconnect_token.cancelled() => break,
                line = stdin_rx.recv() => match line {
                    Some(Ok(line)) => line,
                    Some(Err(err)) => {
                        error!("Failed reading stdin: {err}");
                        break;
                    }
                    None => break,
                },
            };
            if let Some(client_name) = stdio_initialize_client_name(&line)
                && let Some(initialize_client_name_tx) = initialize_client_name_tx.take()
            {
                let _ = initialize_client_name_tx.send(client_name);
            }
            let forwarded = tokio::select! {
                biased;
                _ = reader_disconnect_token.cancelled() => false,
                forwarded = forward_incoming_message(
                    &transport_event_tx_for_reader,
                    &writer_tx_for_reader,
                    connection_id,
                    &line,
                ) => forwarded,
            };
            if !forwarded {
                break;
            }
        }

        reader_disconnect_token.cancel();
        let _ = transport_event_tx_for_reader
            .send(TransportEvent::ConnectionClosed { connection_id })
            .await;
        debug!("stdin reader finished (EOF)");
    }));

    stdio_handles.push(tokio::spawn(async move {
        loop {
            let queued_message = tokio::select! {
                biased;
                _ = disconnect_token.cancelled() => break,
                queued_message = writer_rx.recv() => match queued_message {
                    Some(queued_message) => queued_message,
                    None => break,
                },
            };
            let Some(mut json) = serialize_outgoing_message(queued_message.message) else {
                continue;
            };
            json.push('\n');
            let (written_tx, written_rx) = oneshot::channel();
            let send_result = tokio::select! {
                biased;
                _ = disconnect_token.cancelled() => break,
                result = stdout_tx.send((json, written_tx)) => result,
            };
            if send_result.is_err() {
                disconnect_token.cancel();
                break;
            }
            let write_result = tokio::select! {
                biased;
                _ = disconnect_token.cancelled() => break,
                result = written_rx => result,
            };
            if write_result.is_err() {
                disconnect_token.cancel();
                break;
            }
            if let Some(write_complete_tx) = queued_message.write_complete_tx {
                let _ = write_complete_tx.send(());
            }
        }
        info!("stdout writer exited (channel closed)");
    }));

    Ok(())
}

fn stdio_initialize_client_name(line: &str) -> Option<String> {
    let message = serde_json::from_str::<JSONRPCMessage>(line).ok()?;
    let JSONRPCMessage::Request(JSONRPCRequest { method, params, .. }) = message else {
        return None;
    };
    if method != "initialize" {
        return None;
    }
    let params = serde_json::from_value::<InitializeParams>(params?).ok()?;
    Some(params.client_info.name)
}
