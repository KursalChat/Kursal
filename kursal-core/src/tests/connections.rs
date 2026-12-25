use crate::network::swarm::{
    ConnInfo, ConnectionKind, PeerConns, PeerDeadlines, choose_connection,
};
use libp2p::{PeerId, swarm::ConnectionId};
use std::time::{Duration, Instant};

fn conn(id: usize) -> ConnectionId {
    ConnectionId::new_unchecked(id)
}

fn conns(peer: PeerId, start: Instant, list: &[(usize, ConnectionKind, u64)]) -> PeerConns {
    list.iter()
        .map(|(id, kind, millis)| {
            let info = ConnInfo {
                peer,
                kind: *kind,
                lan: false,
                established_at: start + Duration::from_millis(*millis),
                probe: false,
                closing: false,
            };
            (conn(*id), info)
        })
        .collect()
}

#[test]
fn new_relay_replaces_old_direct() {
    let peer = PeerId::random();
    let known = conns(
        peer,
        Instant::now(),
        &[
            (1, ConnectionKind::Direct, 0),
            (2, ConnectionKind::Relay, 10_001),
        ],
    );

    let choice = choose_connection(&known, peer).unwrap();
    assert_eq!(choice.keep, conn(2));
    assert_eq!(choice.outdated, vec![conn(1)]);
    assert!(choice.rivals.is_empty());
    assert_eq!(choice.check_delay(false), Some(Duration::from_secs(1)));
}

#[test]
fn direct_beats_relay_opened_at_the_same_moment() {
    let peer = PeerId::random();
    for kind in [ConnectionKind::Direct, ConnectionKind::HolePunch] {
        let known = conns(
            peer,
            Instant::now(),
            &[(1, kind, 0), (2, ConnectionKind::Relay, 10_000)],
        );

        let choice = choose_connection(&known, peer).unwrap();
        assert_eq!(choice.keep, conn(1));
        assert_eq!(choice.rivals, vec![conn(2)]);
        assert_eq!(choice.check_delay(true), Some(Duration::from_secs(1)));
        assert_eq!(choice.check_delay(false), Some(Duration::from_secs(5)));
    }
}

#[test]
fn hole_punched_equals_direct_and_lan_breaks_the_tie() {
    let peer = PeerId::random();
    let mut known = conns(
        peer,
        Instant::now(),
        &[
            (1, ConnectionKind::Direct, 0),
            (2, ConnectionKind::HolePunch, 500),
        ],
    );
    assert_eq!(choose_connection(&known, peer).unwrap().keep, conn(2));

    known.get_mut(&conn(1)).unwrap().lan = true;
    assert_eq!(choose_connection(&known, peer).unwrap().keep, conn(1));
}

#[test]
fn closing_connection_never_wins() {
    let peer = PeerId::random();
    let mut known = conns(
        peer,
        Instant::now(),
        &[
            (1, ConnectionKind::Relay, 0),
            (2, ConnectionKind::Direct, 20_000),
        ],
    );
    known.get_mut(&conn(2)).unwrap().closing = true;

    let choice = choose_connection(&known, peer).unwrap();
    assert_eq!(choice.keep, conn(1));
    assert_eq!(choice.check_delay(true), None);

    known.get_mut(&conn(1)).unwrap().closing = true;
    assert_eq!(choose_connection(&known, peer), None);
}

#[test]
fn probe_loses_whatever_its_age_or_kind() {
    let peer = PeerId::random();
    for (healthy, probe_at) in [
        (ConnectionKind::Relay, 500),
        (ConnectionKind::Relay, 60_000),
        (ConnectionKind::Direct, 60_000),
    ] {
        let mut known = conns(
            peer,
            Instant::now(),
            &[(1, healthy, 0), (2, ConnectionKind::Direct, probe_at)],
        );
        let probe = known.get_mut(&conn(2)).unwrap();
        probe.probe = true;
        probe.lan = true;

        let choice = choose_connection(&known, peer).unwrap();
        assert_eq!(choice.keep, conn(1));
        assert_eq!(choice.rivals, vec![conn(2)]);
        assert!(choice.outdated.is_empty());
    }
}

#[test]
fn probe_is_kept_when_nothing_else_is_open() {
    let peer = PeerId::random();
    let mut known = conns(
        peer,
        Instant::now(),
        &[
            (1, ConnectionKind::Relay, 0),
            (2, ConnectionKind::Direct, 60_000),
        ],
    );
    known.get_mut(&conn(1)).unwrap().closing = true;
    known.get_mut(&conn(2)).unwrap().probe = true;

    let choice = choose_connection(&known, peer).unwrap();
    assert_eq!(choice.keep, conn(2));
    assert_eq!(choice.check_delay(true), None);
}

#[test]
fn three_connections_are_grouped_by_distance_to_the_newest() {
    let peer = PeerId::random();
    let known = conns(
        peer,
        Instant::now(),
        &[
            (1, ConnectionKind::Direct, 0),
            (2, ConnectionKind::Direct, 8_000),
            (3, ConnectionKind::Relay, 16_000),
        ],
    );

    let choice = choose_connection(&known, peer).unwrap();
    assert_eq!(choice.keep, conn(2));
    assert_eq!(choice.rivals, vec![conn(3)]);
    assert_eq!(choice.outdated, vec![conn(1)]);
}

#[test]
fn both_sides_keep_the_same_connection_with_different_numbers() {
    let (alice, bob) = (PeerId::random(), PeerId::random());
    let start = Instant::now();
    let seen_by_alice = conns(
        bob,
        start,
        &[
            (7, ConnectionKind::Relay, 0),
            (8, ConnectionKind::Direct, 40),
            (9, ConnectionKind::HolePunch, 900),
        ],
    );
    let seen_by_bob = conns(
        alice,
        start,
        &[
            (23, ConnectionKind::Relay, 30),
            (22, ConnectionKind::Direct, 25),
            (21, ConnectionKind::Direct, 960),
        ],
    );

    assert_eq!(
        choose_connection(&seen_by_alice, bob).unwrap().keep,
        conn(9)
    );
    assert_eq!(
        choose_connection(&seen_by_bob, alice).unwrap().keep,
        conn(21)
    );
}

#[test]
fn repeated_events_keep_the_earliest_check() {
    let peer = PeerId::random();
    let now = Instant::now();
    let mut checks = PeerDeadlines::default();
    checks.schedule(peer, now + Duration::from_secs(5));
    checks.schedule(peer, now + Duration::from_secs(1));
    checks.schedule(peer, now + Duration::from_secs(8));

    assert!(checks.take_due(now).is_empty());
    assert_eq!(checks.take_due(now + Duration::from_secs(1)), vec![peer]);
    assert!(checks.take_due(now + Duration::from_secs(60)).is_empty());
}
