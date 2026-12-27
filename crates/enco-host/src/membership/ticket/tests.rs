use super::*;
use enco_core::{MemberKind, NodeId, NodeName, RelayCertificate, SealingKey};
use std::str::FromStr;

fn issuer(addresses: &[std::net::SocketAddr]) -> Member {
    Member {
        node: NodeId::new(),
        name: "issuer".parse::<NodeName>().unwrap(),
        kind: MemberKind::full(SealingKey::new("key of issuer".into())),
        identity_key: IdentityKey::new("identity key of issuer".into()),
        endpoint: EndpointId::new("endpoint of issuer".into()),
        addresses: Addresses::new(addresses.iter().copied()).unwrap(),
        relay: None,
    }
}

fn relay() -> Relay {
    Relay {
        url: "https://203.0.113.7:8443".parse().unwrap(),
        certificate: RelayCertificate::new("certificate of the relay".into()),
    }
}

fn pass() -> RelayPass {
    RelayPass::new("pass of the issuer".into())
}

fn roundtrip(ticket: &Ticket) -> Ticket {
    Ticket::from_str(&ticket.to_string()).unwrap()
}

/// The text of a ticket with `addresses` and `relayed`, whatever they are.
fn text(addresses: Addresses, relayed: Option<Relayed>) -> String {
    let carried = Carried {
        endpoint: EndpointId::new("endpoint of issuer".into()),
        addresses,
        relayed,
        identity: ContentHash::of(b"identity key of issuer"),
        secret: data_encoding::HEXLOWER.encode(TicketSecret::generate().as_bytes()),
    };
    let json = serde_json::to_string(&carried).unwrap();
    format!("enco-ticket:{}", BASE64URL_NOPAD.encode(json.as_bytes()))
}

#[test]
fn a_tickets_text_parses_back_to_the_same_ticket() {
    let address = "127.0.0.1:21000".parse().unwrap();
    let issuer = issuer(&[address]);
    let secret = TicketSecret::generate();
    let ticket = Ticket::of(&issuer, None, secret.clone()).unwrap();

    let parsed = roundtrip(&ticket);
    assert_eq!(parsed.endpoint(), ticket.endpoint());
    assert_eq!(parsed.addresses(), ticket.addresses());
    assert!(parsed.relayed().is_none());
    assert_eq!(parsed.secret().as_bytes(), secret.as_bytes());
    assert!(parsed.names(&issuer.identity_key));
    assert!(!parsed.names(&IdentityKey::new("another key".into())));

    // An issuer that declares no address is reached through the Space's relays alone.
    let relayed = Relayed::new(vec![relay()], pass());
    let ticket = Ticket::of(&self::issuer(&[]), relayed, secret).unwrap();
    let parsed = roundtrip(&ticket);
    let relayed = parsed.relayed().unwrap();
    assert!(parsed.addresses().is_empty());
    assert_eq!(relayed.relays(), &[relay()]);
    assert_eq!(relayed.pass().as_str(), pass().as_str());
}

#[test]
fn a_text_without_the_prefix_or_naming_no_route_is_refused() {
    let address = "127.0.0.1:21000".parse().unwrap();
    let ticket = Ticket::of(&issuer(&[address]), None, TicketSecret::generate()).unwrap();
    let text_form = ticket.to_string();
    let stripped = text_form.strip_prefix("enco-ticket:").unwrap();
    assert!(Ticket::from_str(stripped).is_err());

    // An issuer that declares no address issues no ticket while the Space runs no relay.
    assert!(Relayed::new(Vec::new(), pass()).is_none());
    assert!(Ticket::of(&issuer(&[]), None, TicketSecret::generate()).is_none());

    // A text that names no address and no relay, or a pass without a relay, is no ticket.
    assert!(Ticket::from_str(&text(Addresses::default(), None)).is_err());
    let no_relay = Relayed {
        relays: Vec::new(),
        pass: pass(),
    };
    assert!(Ticket::from_str(&text(Addresses::default(), Some(no_relay))).is_err());
}
