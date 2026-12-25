use super::{ConnInfo, ConnectionKind, KursalBehaviour, helpers::is_node_peer};
use libp2p::{Multiaddr, PeerId, Swarm, swarm::ConnectionId};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const SAME_MOMENT: Duration = Duration::from_secs(10);
const EARLY_CHECK: Duration = Duration::from_secs(1);
const LATE_CHECK: Duration = Duration::from_secs(5);

pub type PeerConns = HashMap<ConnectionId, ConnInfo>;

#[derive(Debug, PartialEq, Eq)]
pub struct ConnectionChoice {
    pub keep: ConnectionId,
    pub rivals: Vec<ConnectionId>,
    pub outdated: Vec<ConnectionId>,
}

impl ConnectionChoice {
    pub fn check_delay(&self, we_go_first: bool) -> Option<Duration> {
        if self.rivals.is_empty() && self.outdated.is_empty() {
            None
        } else if we_go_first || !self.outdated.is_empty() {
            Some(EARLY_CHECK)
        } else {
            Some(LATE_CHECK)
        }
    }
}

#[derive(Default)]
pub struct PeerDeadlines(HashMap<PeerId, Instant>);

impl PeerDeadlines {
    pub fn schedule(&mut self, peer_id: PeerId, at: Instant) {
        self.0
            .entry(peer_id)
            .and_modify(|due| *due = at.min(*due))
            .or_insert(at);
    }

    pub fn cancel(&mut self, peer_id: &PeerId) {
        self.0.remove(peer_id);
    }

    pub fn take_due(&mut self, now: Instant) -> Vec<PeerId> {
        let due = self
            .0
            .iter()
            .filter_map(|(peer_id, at)| (*at <= now).then_some(*peer_id))
            .collect();
        self.0.retain(|_, at| *at > now);
        due
    }

    pub async fn wait_for_next(&self) {
        match self.0.values().min() {
            Some(at) => tokio::time::sleep_until((*at).into()).await,
            None => std::future::pending().await,
        }
    }
}

pub fn open_connections(
    peer_conns: &PeerConns,
    peer_id: PeerId,
) -> impl Iterator<Item = (ConnectionId, &ConnInfo)> {
    peer_conns
        .iter()
        .filter(move |(_, info)| info.peer == peer_id && !info.closing)
        .map(|(id, info)| (*id, info))
}

pub fn best_kind(peer_conns: &PeerConns, peer_id: PeerId) -> Option<ConnectionKind> {
    open_connections(peer_conns, peer_id)
        .max_by_key(|(_, info)| info.usefulness())
        .map(|(_, info)| info.kind)
}

pub fn choose_connection(peer_conns: &PeerConns, peer_id: PeerId) -> Option<ConnectionChoice> {
    let (probes, regular): (Vec<_>, Vec<_>) =
        open_connections(peer_conns, peer_id).partition(|(_, info)| info.probe);
    let (contenders, losing_probes) = if regular.is_empty() {
        (probes, regular)
    } else {
        (regular, probes)
    };

    let newest = contenders
        .iter()
        .map(|(_, info)| info.established_at)
        .max()?;
    let (recent, outdated): (Vec<_>, Vec<_>) = contenders
        .into_iter()
        .partition(|(_, info)| newest.duration_since(info.established_at) <= SAME_MOMENT);

    let (keep, _) = recent.iter().copied().max_by_key(|(id, info)| {
        (
            info.kind != ConnectionKind::Relay,
            info.lan,
            info.established_at,
            *id,
        )
    })?;

    Some(ConnectionChoice {
        keep,
        rivals: recent
            .into_iter()
            .chain(losing_probes)
            .map(|(id, _)| id)
            .filter(|id| *id != keep)
            .collect(),
        outdated: outdated.into_iter().map(|(id, _)| id).collect(),
    })
}

pub(super) fn close_connection(
    swarm: &mut Swarm<KursalBehaviour>,
    peer_conns: &mut PeerConns,
    connection_id: ConnectionId,
) {
    if let Some(info) = peer_conns.get_mut(&connection_id) {
        info.closing = true;
    }
    swarm.close_connection(connection_id);
}

pub(super) fn disconnect_peer(
    swarm: &mut Swarm<KursalBehaviour>,
    peer_conns: &mut PeerConns,
    peer_id: PeerId,
) {
    for info in peer_conns.values_mut().filter(|info| info.peer == peer_id) {
        info.closing = true;
    }
    let _ = swarm.disconnect_peer_id(peer_id);
}

pub(super) fn schedule_duplicate_check(
    swarm: &Swarm<KursalBehaviour>,
    peer_conns: &PeerConns,
    duplicate_checks: &mut PeerDeadlines,
    node_addrs: &[Multiaddr],
    peer_id: PeerId,
) {
    if is_node_peer(node_addrs, &peer_id) {
        return;
    }
    if let Some(delay) = choose_connection(peer_conns, peer_id)
        .and_then(|choice| choice.check_delay(*swarm.local_peer_id() < peer_id))
    {
        duplicate_checks.schedule(peer_id, Instant::now() + delay);
    }
}

pub(super) fn close_due_duplicates(
    swarm: &mut Swarm<KursalBehaviour>,
    peer_conns: &mut PeerConns,
    duplicate_checks: &mut PeerDeadlines,
    node_addrs: &[Multiaddr],
) {
    let now = Instant::now();
    for peer_id in duplicate_checks.take_due(now) {
        if is_node_peer(node_addrs, &peer_id) {
            continue;
        }
        let Some(choice) = choose_connection(peer_conns, peer_id) else {
            continue;
        };

        let we_go_first = *swarm.local_peer_id() < peer_id;
        let leave_rivals_for_later = !we_go_first && !choice.outdated.is_empty();
        close_losers(swarm, peer_conns, peer_id, choice.keep, &choice.outdated);
        if !leave_rivals_for_later {
            close_losers(swarm, peer_conns, peer_id, choice.keep, &choice.rivals);
        } else if !choice.rivals.is_empty() {
            duplicate_checks.schedule(peer_id, now + LATE_CHECK);
        }
    }
}

pub(super) fn close_duplicates_now(
    swarm: &mut Swarm<KursalBehaviour>,
    peer_conns: &mut PeerConns,
    node_addrs: &[Multiaddr],
    peer_id: PeerId,
) -> bool {
    if is_node_peer(node_addrs, &peer_id) {
        return false;
    }
    let Some(choice) = choose_connection(peer_conns, peer_id) else {
        return false;
    };
    close_losers(swarm, peer_conns, peer_id, choice.keep, &choice.outdated);
    close_losers(swarm, peer_conns, peer_id, choice.keep, &choice.rivals);
    !choice.outdated.is_empty() || !choice.rivals.is_empty()
}

fn close_losers(
    swarm: &mut Swarm<KursalBehaviour>,
    peer_conns: &mut PeerConns,
    peer_id: PeerId,
    keep: ConnectionId,
    losers: &[ConnectionId],
) {
    for loser in losers {
        log::info!("[conn] closing duplicate {loser} to {peer_id}, keeping {keep}");
        close_connection(swarm, peer_conns, *loser);
    }
}
