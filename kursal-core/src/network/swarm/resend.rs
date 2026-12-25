use super::{
    KursalMsgCodec,
    connections::{PeerConns, PeerDeadlines, open_connections},
};
use libp2p::{
    Multiaddr, PeerId,
    request_response::{Behaviour, OutboundFailure, OutboundRequestId},
};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::time::{Duration, Instant};

const HOLD_LIMIT: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct SentRequests {
    first_tries: HashMap<OutboundRequestId, Vec<u8>>,
    held_back: HashMap<PeerId, Vec<Vec<u8>>>,
    hold_limits: PeerDeadlines,
}

impl SentRequests {
    pub fn send(
        &mut self,
        requests: &mut Behaviour<KursalMsgCodec>,
        peer_id: PeerId,
        data: Vec<u8>,
        addresses: Vec<Multiaddr>,
    ) {
        let copy = data.clone();
        let request_id = requests.send_request_with_addresses(&peer_id, data, addresses);
        self.first_tries.insert(request_id, copy);
    }

    pub fn forget(&mut self, request_id: &OutboundRequestId) {
        self.first_tries.remove(request_id);
    }

    pub fn resend_once(
        &mut self,
        requests: &mut Behaviour<KursalMsgCodec>,
        peer_conns: &PeerConns,
        peer_id: PeerId,
        request_id: &OutboundRequestId,
    ) -> bool {
        let Some(data) = self.first_tries.remove(request_id) else {
            return false;
        };
        if open_connections(peer_conns, peer_id).next().is_none() {
            return false;
        }
        self.held_back.entry(peer_id).or_default().push(data);
        self.hold_limits
            .schedule(peer_id, Instant::now() + HOLD_LIMIT);
        self.release(requests, peer_conns, peer_id);
        true
    }

    pub fn release(
        &mut self,
        requests: &mut Behaviour<KursalMsgCodec>,
        peer_conns: &PeerConns,
        peer_id: PeerId,
    ) {
        let still_closing = peer_conns
            .values()
            .any(|info| info.peer == peer_id && info.closing);
        if !still_closing {
            self.send_held_back(requests, peer_id);
        }
    }

    pub async fn wait_for_hold_limit(&self) {
        self.hold_limits.wait_for_next().await;
    }

    pub fn release_overdue(&mut self, requests: &mut Behaviour<KursalMsgCodec>, now: Instant) {
        for peer_id in self.hold_limits.take_due(now) {
            log::info!("[conn] a connection to {peer_id} is slow to close, sending anyway");
            self.send_held_back(requests, peer_id);
        }
    }

    fn send_held_back(&mut self, requests: &mut Behaviour<KursalMsgCodec>, peer_id: PeerId) {
        self.hold_limits.cancel(&peer_id);
        for data in self.held_back.remove(&peer_id).unwrap_or_default() {
            requests.send_request(&peer_id, data);
        }
    }
}

pub fn lost_its_connection(error: &OutboundFailure) -> bool {
    match error {
        OutboundFailure::ConnectionClosed => true,
        OutboundFailure::Io(err) => err.kind() == ErrorKind::NotConnected,
        _ => false,
    }
}
