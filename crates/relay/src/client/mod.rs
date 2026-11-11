//! Both ends over a relay (docs/MOBILE.md §8.8). The engine uses [`PcEndpoint`] to accept phones
//! and gets a [`Channel`] for each: opaque messages both ways ([`Channel::send`],
//! [`Channel::recv`]), or a plain byte stream ([`Channel::into_io`]). A phone that reaches the
//! PC straight gets the same through [`accept_direct`]. The phone's side ([`connect_phone`]) is
//! what the web app mirrors in JavaScript.

mod admission;
mod admit;
mod app;
mod channel;
mod channel_io;
mod direct;
mod pc;
mod phone;
mod tls;
pub(crate) mod ws;

pub use admission::{Admission, Roster};
pub use app::app_on_relay;
pub use channel::{
    Channel, ChannelCloser, ChannelError, ChannelOptions, ChannelReceiver, ChannelSender,
};
pub use channel_io::ChannelIo;
pub use direct::{DirectOptions, accept_direct};
pub use pc::{Accepted, PcEndpoint, PcOptions, PcStatus};
pub use phone::{ConnectError, PhoneOptions, connect_phone, connect_phone_at};
pub use ws::DialError;
