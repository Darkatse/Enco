//! How the rows a view was built with and the readers of its configuration join.
use super::{KeptSecret, MissingSecret, SecretUser, Secrets};
use enco_core::{SecretName, SecretScope};
use enco_kernel::{ListedSecret, SecretStanding};
use std::collections::BTreeSet;

fn name(name: &str) -> SecretName {
    name.parse().unwrap()
}

fn row(secret: &str, standing: SecretStanding) -> ListedSecret {
    ListedSecret {
        name: name(secret),
        scope: SecretScope::Space,
        version: 1,
        members: BTreeSet::new(),
        standing,
    }
}

fn channel(account: &str) -> SecretUser {
    SecretUser::Channel(account.into())
}

fn endpoint(endpoint: &str) -> SecretUser {
    SecretUser::Endpoint(endpoint.into())
}

/// A secret's name and its readers.
type Row<'a> = (&'a str, &'a [SecretUser]);

fn kept(secrets: &Secrets) -> Vec<Row<'_>> {
    secrets
        .kept
        .iter()
        .map(|KeptSecret { secret, readers }| (secret.name.as_str(), readers.as_slice()))
        .collect()
}

fn missing(secrets: &Secrets) -> Vec<Row<'_>> {
    secrets
        .missing
        .iter()
        .map(|MissingSecret { name, readers }| (name.as_str(), readers.as_slice()))
        .collect()
}

#[test]
fn an_entry_that_reads_a_secret_twice_is_one_reader_of_it() {
    let listed = [row("token", SecretStanding::Open)];
    let reads = [
        (name("token"), channel("telegram")),
        (name("token"), channel("telegram")),
    ];
    let secrets = Secrets::of(&listed, reads.into_iter().collect());
    assert_eq!(kept(&secrets), [("token", &[channel("telegram")][..])]);
    assert_eq!(missing(&secrets), []);
}

#[test]
fn a_read_secret_without_a_row_is_missing_with_all_its_readers() {
    let reads = [
        (name("key"), channel("telegram")),
        (name("key"), endpoint("chat")),
        (name("unread"), endpoint("other")),
    ];
    let listed = [row("unread", SecretStanding::Open)];
    let secrets = Secrets::of(&listed, reads.into_iter().collect());
    assert_eq!(kept(&secrets), [("unread", &[endpoint("other")][..])]);
    assert_eq!(
        missing(&secrets),
        [("key", &[endpoint("chat"), channel("telegram")][..])]
    );
}

#[test]
fn a_read_secret_whose_rows_are_not_open_is_missing_and_still_kept() {
    let unopenable = SecretStanding::Unopenable {
        reason: "wrong key".into(),
    };
    let listed = [
        row("broken", unopenable),
        row("elsewhere", SecretStanding::NotUsedHere),
    ];
    let reads = [
        (name("broken"), endpoint("chat")),
        (name("elsewhere"), channel("telegram")),
    ];
    let secrets = Secrets::of(&listed, reads.into_iter().collect());
    let broken = ("broken", &[endpoint("chat")][..]);
    let elsewhere = ("elsewhere", &[channel("telegram")][..]);
    assert_eq!(kept(&secrets), [broken, elsewhere]);
    assert_eq!(missing(&secrets), [broken, elsewhere]);
}
