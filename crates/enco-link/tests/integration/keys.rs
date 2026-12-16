//! A node's keys for the link are created once, and open only as the ones its record names.
use crate::support::Node;
use enco_host::key_file::KeyError;
use enco_link::Keys;

#[test]
fn keys_are_created_once_and_open_only_as_the_ones_the_record_names() {
    let (node, other) = (Node::new("laptop", &[]), Node::new("vps", &[]));
    let public = Keys::ensure(&node.files).unwrap();
    assert_eq!(public.identity_key, node.member.identity_key);
    assert_eq!(public.endpoint, node.member.endpoint);
    Keys::open(&node.files, &node.member).unwrap();

    for (kept, others) in [
        (&node.files.identity, &other.files.identity),
        (&node.files.endpoint, &other.files.endpoint),
    ] {
        let own = std::fs::read(kept).unwrap();
        std::fs::copy(others, kept).unwrap();
        let refused = Keys::open(&node.files, &node.member);
        assert!(
            matches!(&refused, Err(KeyError::Mismatch { path }) if path == kept),
            "{refused:?}"
        );
        std::fs::remove_file(kept).unwrap();
        let refused = Keys::open(&node.files, &node.member);
        assert!(
            matches!(&refused, Err(KeyError::Missing { path }) if path == kept),
            "{refused:?}"
        );
        std::fs::write(kept, own).unwrap();
    }
    Keys::open(&node.files, &node.member).unwrap();
}
