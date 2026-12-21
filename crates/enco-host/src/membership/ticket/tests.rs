use super::*;
use enco_core::{NodeId, NodeName, SealingKey};
use std::str::FromStr;

fn issuer(addresses: &[std::net::SocketAddr]) -> Member {
    Member {
        node: NodeId::new(),
        name: "issuer".parse::<NodeName>().unwrap(),
        sealing_key: SealingKey::new("key of issuer".into()),
        identity_key: IdentityKey::new("identity key of issuer".into()),
        endpoint: EndpointId::new("endpoint of issuer".into()),
        addresses: Addresses::new(addresses.iter().copied()).unwrap(),
    }
}

fn roundtrip(ticket: &Ticket) -> Ticket {
    Ticket::from_str(&ticket.to_string()).unwrap()
}

#[test]
fn a_tickets_text_parses_back_to_the_same_ticket() {
    let address = "127.0.0.1:21000".parse().unwrap();
    let issuer = issuer(&[address]);
    let secret = TicketSecret::generate();
    let ticket = Ticket::of(&issuer, secret.clone()).unwrap();

    let parsed = roundtrip(&ticket);
    assert_eq!(parsed.endpoint(), ticket.endpoint());
    assert_eq!(parsed.addresses(), ticket.addresses());
    assert_eq!(parsed.secret().as_bytes(), secret.as_bytes());
    assert!(parsed.names(&issuer.identity_key));
    assert!(!parsed.names(&IdentityKey::new("another key".into())));
}

#[test]
fn a_text_without_the_prefix_or_naming_no_address_is_refused() {
    let address = "127.0.0.1:21000".parse().unwrap();
    let issuer = issuer(&[address]);
    let ticket = Ticket::of(&issuer, TicketSecret::generate()).unwrap();
    let text = ticket.to_string();
    let stripped = text.strip_prefix("enco-ticket:").unwrap();
    assert!(Ticket::from_str(stripped).is_err());

    // A ticket whose carried addresses are empty.
    let carried = Carried {
        endpoint: ticket.endpoint().clone(),
        addresses: Addresses::default(),
        identity: ticket.identity,
        secret: data_encoding::HEXLOWER.encode(ticket.secret().as_bytes()),
    };
    let json = serde_json::to_string(&carried).unwrap();
    let text = format!("enco-ticket:{}", BASE64URL_NOPAD.encode(json.as_bytes()));
    assert!(Ticket::from_str(&text).is_err());
}
