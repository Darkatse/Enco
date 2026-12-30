//! Ports for nodes and relays of tests to listen at. The tests of `enco` use this file as well.
//!
//! A port is asked whether anything answers there, and not bound to find out. On macOS one can be
//! bound at every address while another program listens at the loopback address, and what connects
//! there then reaches that program. A process that a test starts at that moment may also inherit
//! the socket, and would keep the port for as long as it runs.
use std::{
    io::{self, ErrorKind},
    net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket},
    sync::atomic::{AtomicU16, Ordering},
    time::Duration,
};

/// A loopback address for a node to declare, at a UDP port that is free and stays free until
/// the node binds it.
pub fn free_address() -> SocketAddr {
    let ask = |port| {
        let asks = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let patience = Duration::from_millis(100);
        asks.set_read_timeout(Some(patience)).unwrap();
        asks.connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        asks.send(&[0]).and_then(|_| asks.recv(&mut [0]))
    };
    (Ipv4Addr::LOCALHOST, free_port(ask)).into()
}

/// A TCP port for a relay to listen at, free and staying free until the relay binds it.
pub fn free_tcp_port() -> u16 {
    free_port(|port| TcpStream::connect((Ipv4Addr::LOCALHOST, port)))
}

/// A port at which nothing listens, for it refuses what `ask` asks of it. It stays free until
/// whoever wants it binds it.
///
/// The ports lie below the range the system assigns from, and each is handed out once. So no
/// socket that asks the system for a port, in this process or another, takes one in between.
fn free_port<T>(ask: impl Fn(u16) -> io::Result<T>) -> u16 {
    static HANDED_OUT: AtomicU16 = AtomicU16::new(0);
    // Processes that run at once start apart.
    let start = u16::try_from(std::process::id() % 100).unwrap() * 100;
    loop {
        let port = 20_000 + (start + HANDED_OUT.fetch_add(1, Ordering::Relaxed)) % 10_000;
        if ask(port).is_err_and(|error| error.kind() == ErrorKind::ConnectionRefused) {
            return port;
        }
    }
}
