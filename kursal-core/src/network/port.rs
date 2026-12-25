use crate::notice::Notice;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener, UdpSocket};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortProblem {
    InUse,
    NotAllowed,
}

impl PortProblem {
    pub fn notice(self, port: u16) -> Notice {
        match self {
            PortProblem::InUse => Notice::minor("port_in_use"),
            PortProblem::NotAllowed => Notice::minor("port_not_allowed"),
        }
        .with("port", port)
    }
}

pub fn check_port(port: u16) -> Option<PortProblem> {
    if port == 0 {
        return None;
    }

    let address = (Ipv4Addr::UNSPECIFIED, port);
    let err = TcpListener::bind(address)
        .and_then(|_| UdpSocket::bind(address))
        .err()?;

    match err.kind() {
        ErrorKind::AddrInUse => Some(PortProblem::InUse),
        ErrorKind::PermissionDenied => Some(PortProblem::NotAllowed),
        _ => None,
    }
}
