use either::Either;
use libp2p::{
    Multiaddr, PeerId,
    autonat::v2::{client, server},
    core::{Endpoint, transport::PortUse},
    swarm::{
        ConnectionDenied, ConnectionId, FromSwarm, NetworkBehaviour, THandler, THandlerInEvent,
        THandlerOutEvent, ToSwarm, behaviour::toggle::Toggle,
    },
};
use std::{
    collections::{HashSet, VecDeque},
    task::{Context, Poll},
};

#[derive(NetworkBehaviour)]
pub struct AutonatRoles {
    client: client::Behaviour,
    server: Toggle<server::Behaviour>,
}

pub enum AutonatEvent {
    Roles(AutonatRolesEvent),
    DialBackReceived {
        peer_id: PeerId,
        connection_id: ConnectionId,
    },
}

pub struct Autonat {
    roles: AutonatRoles,
    dial_backs: HashSet<ConnectionId>,
    received: VecDeque<(PeerId, ConnectionId)>,
}

impl Autonat {
    pub fn new(serves_others: bool) -> Self {
        Self {
            roles: AutonatRoles {
                client: client::Behaviour::default(),
                server: serves_others.then(server::Behaviour::default).into(),
            },
            dial_backs: HashSet::new(),
            received: VecDeque::new(),
        }
    }

    pub fn is_dial_back(&self, connection_id: &ConnectionId) -> bool {
        self.dial_backs.contains(connection_id)
    }
}

impl NetworkBehaviour for Autonat {
    type ConnectionHandler = THandler<AutonatRoles>;
    type ToSwarm = AutonatEvent;

    fn handle_pending_inbound_connection(
        &mut self,
        connection_id: ConnectionId,
        local_addr: &Multiaddr,
        remote_addr: &Multiaddr,
    ) -> Result<(), ConnectionDenied> {
        self.roles
            .handle_pending_inbound_connection(connection_id, local_addr, remote_addr)
    }

    fn handle_established_inbound_connection(
        &mut self,
        connection_id: ConnectionId,
        peer: PeerId,
        local_addr: &Multiaddr,
        remote_addr: &Multiaddr,
    ) -> Result<THandler<Self>, ConnectionDenied> {
        self.roles.handle_established_inbound_connection(
            connection_id,
            peer,
            local_addr,
            remote_addr,
        )
    }

    fn handle_pending_outbound_connection(
        &mut self,
        connection_id: ConnectionId,
        maybe_peer: Option<PeerId>,
        addresses: &[Multiaddr],
        effective_role: Endpoint,
    ) -> Result<Vec<Multiaddr>, ConnectionDenied> {
        self.roles.handle_pending_outbound_connection(
            connection_id,
            maybe_peer,
            addresses,
            effective_role,
        )
    }

    fn handle_established_outbound_connection(
        &mut self,
        connection_id: ConnectionId,
        peer: PeerId,
        addr: &Multiaddr,
        role_override: Endpoint,
        port_use: PortUse,
    ) -> Result<THandler<Self>, ConnectionDenied> {
        self.roles.handle_established_outbound_connection(
            connection_id,
            peer,
            addr,
            role_override,
            port_use,
        )
    }

    fn on_swarm_event(&mut self, event: FromSwarm) {
        match &event {
            FromSwarm::ConnectionClosed(closed) => {
                self.dial_backs.remove(&closed.connection_id);
            }
            FromSwarm::DialFailure(failed) => {
                self.dial_backs.remove(&failed.connection_id);
            }
            _ => {}
        }
        self.roles.on_swarm_event(event);
    }

    fn on_connection_handler_event(
        &mut self,
        peer_id: PeerId,
        connection_id: ConnectionId,
        event: THandlerOutEvent<Self>,
    ) {
        if matches!(event, Either::Left(Either::Right(_))) && self.dial_backs.insert(connection_id)
        {
            self.received.push_back((peer_id, connection_id));
        }
        self.roles
            .on_connection_handler_event(peer_id, connection_id, event);
    }

    fn poll(
        &mut self,
        cx: &mut Context<'_>,
    ) -> Poll<ToSwarm<Self::ToSwarm, THandlerInEvent<Self>>> {
        if let Some((peer_id, connection_id)) = self.received.pop_front() {
            return Poll::Ready(ToSwarm::GenerateEvent(AutonatEvent::DialBackReceived {
                peer_id,
                connection_id,
            }));
        }

        self.roles.poll(cx).map(|event| {
            if let ToSwarm::Dial { opts } = &event {
                self.dial_backs.insert(opts.connection_id());
            }
            event.map_out(AutonatEvent::Roles)
        })
    }
}
