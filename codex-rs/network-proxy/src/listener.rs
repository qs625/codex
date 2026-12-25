use rama_core::Service;
use rama_core::extensions::ExtensionsMut;
use rama_core::rt::Executor;
use rama_net::stream::Socket;
use rama_net::stream::SocketInfo;
use rama_tcp::TcpStream;
use rama_tcp::server::TcpListener;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;
use tracing::trace;
use tracing::warn;

/// Accept connections from `listener` and serve each on a task owned by the
/// listener loop.
///
/// Unlike `rama_tcp::server::TcpListener::serve`, accepted connection tasks are
/// kept in a `JoinSet`: when this future is dropped (for example because the
/// proxy handle aborted the listener task) the in-flight connection tasks are
/// aborted too, so upgraded CONNECT/MITM tunnels and SOCKS5 relays do not
/// outlive the proxy listener.
pub(crate) async fn serve_listener<S>(listener: TcpListener, service: S)
where
    S: Service<TcpStream>,
{
    let service = Arc::new(service);
    let mut connections = JoinSet::new();

    loop {
        match listener.accept().await {
            Ok((mut stream, peer_addr)) => {
                let local_addr = stream.local_addr().ok();
                stream
                    .extensions_mut()
                    .insert(SocketInfo::new(local_addr, peer_addr.into()));
                stream.extensions_mut().insert(Executor::new());
                let service = service.clone();
                connections.spawn(async move {
                    let _ = service.serve(stream).await;
                });
                while connections.try_join_next().is_some() {}
            }
            Err(err) => {
                if rama_net::conn::is_connection_error(&err) {
                    trace!("proxy listener accept connection error: {err}");
                } else {
                    warn!("proxy listener accept error: {err}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                while connections.try_join_next().is_some() {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn aborting_listener_aborts_accepted_connections() {
        let listener = TcpListener::build()
            .bind(std::net::SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let dropped = Arc::new(AtomicBool::new(false));
        let dropped_for_service = dropped.clone();

        let service = rama_core::service::service_fn(move |mut stream: TcpStream| {
            let dropped = dropped_for_service.clone();
            async move {
                struct MarkDropped(Arc<AtomicBool>);
                impl Drop for MarkDropped {
                    fn drop(&mut self) {
                        self.0.store(true, Ordering::SeqCst);
                    }
                }
                let _marker = MarkDropped(dropped);
                // Signal the test that this connection is being served, then
                // block forever: the only way out is task abort on listener drop.
                tokio::io::AsyncWriteExt::write_all(&mut stream, b"ready").await?;
                std::future::pending::<()>().await;
                Ok::<(), std::io::Error>(())
            }
        });

        let listener_task = tokio::spawn(serve_listener(listener, service));
        let mut client = tokio::net::TcpStream::connect(addr)
            .await
            .expect("connect to listener");
        let mut buf = [0_u8; 5];
        tokio::time::timeout(Duration::from_secs(2), client.read_exact(&mut buf))
            .await
            .expect("connection handler must start")
            .expect("read ready signal");
        assert_eq!(&buf, b"ready");
        assert!(
            !dropped.load(Ordering::SeqCst),
            "connection handler must still be running before the listener is aborted"
        );

        listener_task.abort();
        let _ = listener_task.await;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while !dropped.load(Ordering::SeqCst) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            dropped.load(Ordering::SeqCst),
            "aborting the listener must abort accepted connection tasks"
        );
    }
}
