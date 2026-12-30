//! Who may connect, and the "is my friend playing?" check.
//!
//! Everything here runs as soon as iroh knows who is calling, before the game
//! hears about the connection. Strangers are turned away. A presence check
//! uses its own ALPN and is answered inside the refusal, so it never becomes a
//! session and works between different versions of the game.

use iroh::{
    EndpointId,
    endpoint::{
        AfterHandshakeOutcome, ApplicationClose, ConnectError, ConnectingError, Connection,
        ConnectionError, EndpointHooks, Side, VarInt, WeakConnectionHandle,
    },
};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::{sync::Notify, task::JoinSet};

/// Never changes, whatever happens to the game's own protocol.
pub const PRESENCE_ALPN: &[u8] = b"tsb-presence/1";

const REFUSED: VarInt = VarInt::from_u32(1);
const STATUS: VarInt = VarInt::from_u32(2);

const PROBE_ASKS: u32 = 4;
const PROBE_ASK_EVERY: Duration = Duration::from_secs(2);

pub fn game_alpn(protocol: u32) -> Vec<u8> {
    format!("tsb/{protocol}").into_bytes()
}

/// The answer to a presence check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub protocol: u32,
    /// Hosting a game, alone or not.
    pub playing: bool,
    /// There is room for whoever asked.
    pub open: bool,
}

impl Status {
    /// Later versions may add bytes at the end, but never change these.
    fn encode(self) -> Vec<u8> {
        let mut bytes = self.protocol.to_le_bytes().to_vec();
        bytes.push(u8::from(self.playing) | u8::from(self.open) << 1);
        bytes
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let (protocol, rest) = bytes.split_first_chunk()?;
        let flags = rest.first()?;
        Some(Self {
            protocol: u32::from_le_bytes(*protocol),
            playing: flags & 1 != 0,
            open: flags & 2 != 0,
        })
    }
}

/// What the game last said about itself.
#[derive(Debug, Default)]
pub struct Sign {
    pub protocol: u32,
    pub playing: bool,
    /// Who is in the game now, apart from the host.
    pub guests: Vec<EndpointId>,
    pub max_guests: usize,
    /// Peers that asked since the game last looked. Whoever asks is awake.
    pub knocks: Vec<EndpointId>,
    /// Live game connections, both ways, so that `hang_up` can close them.
    pub(crate) connections: Vec<WeakConnectionHandle>,
    /// How often anyone asked.
    pub questions: usize,
}

impl Sign {
    /// Close every game connection with a reason. aeronet does so too, but it
    /// often drops the connection first, and then the reason never leaves.
    pub fn hang_up(&mut self, reason: &str) {
        for connection in self.connections.drain(..) {
            if let Some(connection) = connection.upgrade() {
                connection.close(VarInt::from_u32(0), reason.as_bytes());
            }
        }
    }

    fn remember(&mut self, connection: &Connection) {
        self.connections.retain(|c| c.upgrade().is_some());
        self.connections.push(connection.weak_handle());
    }

    /// Someone who is already in the list is coming back, and has a place.
    pub fn has_room_for(&self, id: &EndpointId) -> bool {
        self.guests.iter().filter(|g| *g != id).count() < self.max_guests
    }
}

#[derive(Clone, Debug)]
pub struct Door {
    pub allowed: Arc<[EndpointId]>,
    pub sign: Arc<Mutex<Sign>>,
}

impl EndpointHooks for Door {
    async fn after_handshake<'a>(&'a self, conn: &'a Connection) -> AfterHandshakeOutcome {
        if conn.side() == Side::Client {
            if conn.alpn() != PRESENCE_ALPN {
                self.sign.lock().unwrap().remember(conn);
            }
            return AfterHandshakeOutcome::Accept;
        }
        let id = conn.remote_id();
        if !self.allowed.contains(&id) {
            return AfterHandshakeOutcome::Reject {
                error_code: REFUSED,
                reason: b"refused".to_vec(),
            };
        }
        let mut sign = self.sign.lock().unwrap();
        if conn.alpn() != PRESENCE_ALPN {
            sign.remember(conn);
            return AfterHandshakeOutcome::Accept;
        }
        sign.questions += 1;
        if !sign.knocks.contains(&id) {
            sign.knocks.push(id);
        }
        AfterHandshakeOutcome::Reject {
            error_code: STATUS,
            reason: Status {
                protocol: sign.protocol,
                playing: sign.playing,
                open: sign.has_room_for(&id),
            }
            .encode(),
        }
    }
}

/// Ask a peer what it is doing. `None` when it cannot be reached. Asks again
/// before the first question has timed out: at start-up, and on bad Wi-Fi, the
/// first one often gets lost.
///
/// `knock` tells that the peer is in reach after all, so ask again at once.
/// That works only once in each round, and never cancels a question: the peer
/// does the same, and two games must not set each other off for ever.
pub async fn probe(endpoint: iroh::Endpoint, id: EndpointId, knock: Arc<Notify>) -> Option<Status> {
    let mut asks = JoinSet::new();
    let mut knocked = false;
    for _ in 0..PROBE_ASKS {
        asks.spawn(ask(endpoint.clone(), id));
        let answer = async {
            while let Some(answer) = asks.join_next().await {
                if let Ok(Some(status)) = answer {
                    return status;
                }
            }
            std::future::pending().await
        };
        tokio::select! {
            status = answer => return Some(status),
            () = knock.notified(), if !knocked => knocked = true,
            () = tokio::time::sleep(PROBE_ASK_EVERY) => {}
        }
    }
    None
}

async fn ask(endpoint: iroh::Endpoint, id: EndpointId) -> Option<Status> {
    let end = match endpoint.connect(id, PRESENCE_ALPN).await {
        Ok(conn) => conn.closed().await,
        Err(e) => connection_error(&e)?.clone(),
    };
    match end {
        ConnectionError::ApplicationClosed(ApplicationClose { error_code, reason })
            if error_code == STATUS =>
        {
            Status::decode(&reason)
        }
        _ => None,
    }
}

pub fn connection_error(error: &ConnectError) -> Option<&ConnectionError> {
    match error {
        ConnectError::Connection { source, .. }
        | ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } => Some(source),
        _ => None,
    }
}

/// The other side speaks none of our protocol versions (TLS alert 120).
pub fn is_version_mismatch(error: &ConnectError) -> bool {
    let code = match connection_error(error) {
        Some(ConnectionError::ConnectionClosed(close)) => close.error_code,
        Some(ConnectionError::TransportError(e)) => e.code,
        _ => return false,
    };
    code == iroh::endpoint::TransportErrorCode::crypto(120)
}

/// The other side's door refused us.
pub fn is_refusal(error: &ConnectionError) -> bool {
    matches!(error, ConnectionError::ApplicationClosed(c) if c.error_code == REFUSED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_survives_the_trip() {
        for (playing, open) in [(false, false), (true, false), (false, true), (true, true)] {
            let status = Status {
                protocol: 70_000,
                playing,
                open,
            };
            let mut bytes = status.encode();
            bytes.push(9); // from a later version
            assert_eq!(Status::decode(&bytes), Some(status));
        }
        assert_eq!(Status::decode(b"tsb"), None);
    }
}
