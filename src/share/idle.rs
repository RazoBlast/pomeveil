// Apply the idle limit to both directions of a TLS connection. Session expiry
// remains the responsibility of the listener that owns the runtime.
use std::{
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    time::{Instant, timeout_at},
};
pub(super) struct Tracked<T> {
    inner: T,
    last: Arc<Mutex<Instant>>,
}
impl<T: AsyncRead + Unpin> AsyncRead for Tracked<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let n = buf.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if buf.filled().len() > n {
            *self.last.lock().unwrap() = Instant::now();
        }
        result
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for Tracked<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.inner).poll_write(cx, buf);
        if matches!(result,Poll::Ready(Ok(n)) if n>0) {
            *self.last.lock().unwrap() = Instant::now();
        }
        result
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
pub(super) async fn serve<T, F: Future>(
    inner: T,
    limit: Duration,
    start: impl FnOnce(Tracked<T>) -> F,
) -> Option<F::Output> {
    let last = Arc::new(Mutex::new(Instant::now()));
    let connection = start(Tracked {
        inner,
        last: last.clone(),
    });
    tokio::pin!(connection);
    loop {
        let deadline = *last.lock().unwrap() + limit;
        if deadline <= Instant::now() {
            return None;
        }
        if let Ok(done) = timeout_at(deadline, &mut connection).await {
            return Some(done);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn progress_extends_but_stall_expires() {
        let (mut peer, stream) = tokio::io::duplex(32);
        let period = Duration::from_millis(100);
        let writer = async move {
            for _ in 0..4 {
                tokio::time::sleep(period / 3).await;
                peer.write_all(&[1]).await.unwrap();
            }
            peer
        };
        let mut bytes = Vec::new();
        let reader = serve(stream, period, |tracked| async {
            let mut stream = tracked;
            stream.read_to_end(&mut bytes).await
        });
        let (_, result) = tokio::join!(writer, reader);
        assert!(result.is_none());
        assert_eq!(bytes, [1; 4]);
    }
}
