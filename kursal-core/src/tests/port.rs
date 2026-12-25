use crate::network::port::{PortProblem, check_port};
use std::net::{TcpListener, UdpSocket};

#[test]
fn a_taken_port_is_noticed_for_tcp_and_udp() {
    let tcp = TcpListener::bind("0.0.0.0:0").unwrap();
    let udp = UdpSocket::bind("0.0.0.0:0").unwrap();

    for port in [
        tcp.local_addr().unwrap().port(),
        udp.local_addr().unwrap().port(),
    ] {
        assert_eq!(check_port(port), Some(PortProblem::InUse));
    }
    assert_eq!(check_port(0), None);
}
