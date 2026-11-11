//! A channel as a byte stream, for a protocol that frames itself (lines of JSON, like the local
//! channel between a1pa's interfaces): `AsyncRead + AsyncWrite`, with the channel's own end
//! kept: a normal end reads as end of file, any other as an error.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio_util::sync::PollSender;

use super::channel::{ChannelError, ChannelReceiver, Outgoing, SenderLife, Shared};

/// See [`super::Channel::into_io`]. Each write is one message: wrap it in a `BufWriter` to
/// gather small writes.
pub struct ChannelIo {
    tx: PollSender<Outgoing>,
    rx: ChannelReceiver,
    shared: Arc<Shared>,
    /// Keeps the channel open while the stream lives (dropped with it: close after the queue).
    _life: Arc<SenderLife>,
    unread: Vec<u8>,
    at: usize,
}

impl ChannelIo {
    pub(crate) fn new(
        tx: PollSender<Outgoing>,
        rx: ChannelReceiver,
        shared: Arc<Shared>,
        life: Arc<SenderLife>,
    ) -> ChannelIo {
        ChannelIo {
            tx,
            rx,
            shared,
            _life: life,
            unread: Vec::new(),
            at: 0,
        }
    }
}

/// The channel's end as the stream reports it.
fn ended(why: ChannelError) -> io::Result<()> {
    let kind = match why {
        ChannelError::Closed => return Ok(()),
        ChannelError::Refused => io::ErrorKind::PermissionDenied,
        ChannelError::Lost { .. } => io::ErrorKind::ConnectionAborted,
        ChannelError::Timeout => io::ErrorKind::TimedOut,
        ChannelError::Tampered | ChannelError::TooLarge => io::ErrorKind::InvalidData,
    };
    Err(io::Error::new(kind, why))
}

impl AsyncRead for ChannelIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            if this.at < this.unread.len() {
                let n = buf.remaining().min(this.unread.len() - this.at);
                buf.put_slice(&this.unread[this.at..this.at + n]);
                this.at += n;
                return Poll::Ready(Ok(()));
            }
            match this.rx.inc.poll_recv(cx) {
                Poll::Ready(Some(message)) => {
                    this.unread = message;
                    this.at = 0;
                }
                // The reader task is gone: the channel is over.
                Poll::Ready(None) => return Poll::Ready(ended(this.shared.reason())),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl AsyncWrite for ChannelIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let failed = |shared: &Shared| {
            let why = match shared.reason() {
                ChannelError::Closed => io::Error::from(io::ErrorKind::BrokenPipe),
                other => ended(other)
                    .err()
                    .unwrap_or_else(|| io::ErrorKind::BrokenPipe.into()),
            };
            Poll::Ready(Err(why))
        };
        match this.tx.poll_reserve(cx) {
            Poll::Ready(Ok(())) => match this.tx.send_item(Outgoing::Message(data.to_vec())) {
                Ok(()) => Poll::Ready(Ok(data.len())),
                Err(_) => failed(&this.shared),
            },
            Poll::Ready(Err(_)) => failed(&this.shared),
            Poll::Pending => Poll::Pending,
        }
    }

    /// Messages leave in order through the writer task; there is nothing held here.
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    /// The protocol has no half close: writing stops here, reading goes on, and the channel
    /// closes when the stream is dropped.
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
