use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;

/// Copy bytes between `a` and `b` until both directions finish or the tunnel
/// has been idle (no bytes in either direction) for `idle_timeout`.
///
/// When one side reaches EOF its write half is shut down and the other
/// direction keeps forwarding until it also finishes (matching
/// `tokio::io::copy_bidirectional`), bounded by the idle timeout.
///
/// Both directions are driven inside this future (no detached tasks), so
/// dropping it — for example when the listener aborts a connection task —
/// closes both sockets immediately.
pub(crate) async fn forward_with_idle_timeout<A, B>(
    a: A,
    b: B,
    idle_timeout: Duration,
) -> io::Result<()>
where
    A: AsyncRead + AsyncWrite,
    B: AsyncRead + AsyncWrite,
{
    let (a_read, a_write) = tokio::io::split(a);
    let (b_read, b_write) = tokio::io::split(b);
    let last_activity = Arc::new(AtomicU64::new(0));
    let started = Instant::now();

    let mut a_to_b = std::pin::pin!(copy_tracking(
        a_read,
        b_write,
        last_activity.clone(),
        started
    ));
    let mut b_to_a = std::pin::pin!(copy_tracking(
        b_read,
        a_write,
        last_activity.clone(),
        started
    ));
    let mut a_done = false;
    let mut b_done = false;
    let tick = (idle_timeout / 4).max(Duration::from_millis(50));

    while !(a_done && b_done) {
        tokio::select! {
            result = a_to_b.as_mut(), if !a_done => {
                a_done = true;
                if let Err(err) = result
                    && !rama_net::conn::is_connection_error(&err)
                {
                    return Err(err);
                }
            }
            result = b_to_a.as_mut(), if !b_done => {
                b_done = true;
                if let Err(err) = result
                    && !rama_net::conn::is_connection_error(&err)
                {
                    return Err(err);
                }
            }
            _ = tokio::time::sleep(tick) => {
                let idle_ms = started
                    .elapsed()
                    .saturating_sub(Duration::from_millis(last_activity.load(Ordering::Relaxed)));
                if idle_ms >= idle_timeout {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}

async fn copy_tracking<R, W>(
    mut reader: R,
    mut writer: W,
    last_activity: Arc<AtomicU64>,
    started: Instant,
) -> io::Result<u64>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buf = [0_u8; 8192];
    let mut copied = 0_u64;
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            let _ = writer.shutdown().await;
            return Ok(copied);
        }
        writer.write_all(&buf[..n]).await?;
        writer.flush().await?;
        copied += n as u64;
        last_activity.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn idle_timeout_closes_stalled_tunnel() {
        let (a, _a_peer) = tokio::io::duplex(1024);
        let (b, _b_peer) = tokio::io::duplex(1024);
        let started = Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            forward_with_idle_timeout(a, b, Duration::from_millis(100)),
        )
        .await;
        assert!(result.is_ok(), "idle timeout should close the tunnel");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn data_is_forwarded_both_directions() {
        let (a, mut a_peer) = tokio::io::duplex(1024);
        let (b, mut b_peer) = tokio::io::duplex(1024);
        let task = tokio::spawn(forward_with_idle_timeout(a, b, Duration::from_secs(5)));
        a_peer.write_all(b"ping").await.unwrap();
        let mut buf = [0_u8; 4];
        b_peer.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"ping");
        b_peer.write_all(b"pong").await.unwrap();
        a_peer.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"pong");
        drop(a_peer);
        drop(b_peer);
        let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
    }

    #[tokio::test]
    async fn dropping_forward_closes_both_sides() {
        let (a, mut a_peer) = tokio::io::duplex(1024);
        let (b, mut b_peer) = tokio::io::duplex(1024);
        let forward = tokio::spawn(forward_with_idle_timeout(a, b, Duration::from_secs(60)));
        tokio::time::sleep(Duration::from_millis(20)).await;
        forward.abort();
        let _ = forward.await;

        let mut buf = [0_u8; 1];
        let read = tokio::time::timeout(Duration::from_secs(2), a_peer.read(&mut buf)).await;
        assert!(
            matches!(read, Ok(Ok(0))),
            "peer must observe EOF once the tunnel future is dropped: {read:?}"
        );
        let read = tokio::time::timeout(Duration::from_secs(2), b_peer.read(&mut buf)).await;
        assert!(
            matches!(read, Ok(Ok(0))),
            "peer must observe EOF once the tunnel future is dropped: {read:?}"
        );
    }
}
