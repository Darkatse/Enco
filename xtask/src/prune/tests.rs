use super::{Freed, PathBuf, name, unused};
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

const LIVE: &str = "065fc3cbb75ad8ea";
const DEAD: &str = "165fc3cbb75ad8ea";

/// Write the file `name` in `profile` as if at `second`.
fn write(profile: &Path, name: &str, second: u64) {
    let path = profile.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "compiled").unwrap();
    let written = SystemTime::UNIX_EPOCH + Duration::from_secs(second);
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(written).unwrap();
}

/// An empty profile directory for the test `test`.
fn profile(test: &str) -> PathBuf {
    let profile = std::env::temp_dir().join(format!("xtask-{test}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&profile);
    fs::create_dir_all(profile.join("deps")).unwrap();
    profile
}

/// The names of what `profile` holds that the live unit does not use.
fn doomed(profile: &Path) -> BTreeSet<String> {
    let deps = super::entries(&profile.join("deps")).unwrap();
    let mut doomed = Vec::new();
    unused(profile, deps, |hash| hash == LIVE, &mut doomed).unwrap();
    let names = doomed.iter().map(|path| name(path).unwrap().to_owned());
    names.collect()
}

/// A unit's objects from its last compilation stay, and of two that end at the same time both
/// do. An object that every compilation gives the same name is its last.
#[test]
fn only_objects_a_later_compilation_replaced_go() {
    let profile = profile("objects");
    for (name, second) in [
        (format!("deps/host-{LIVE}.unchanged.first.rcgu.o"), 1),
        (format!("deps/host-{LIVE}.changed.first.rcgu.o"), 1),
        (format!("deps/host-{LIVE}.unchanged.second.rcgu.o"), 1),
        (format!("deps/host-{LIVE}.changed.second.rcgu.o"), 2),
        (format!("deps/host-{LIVE}.unchanged.third.rcgu.o"), 1),
        (format!("deps/host-{LIVE}.changed.third.rcgu.o"), 2),
        (format!("deps/host-{LIVE}.host.0f-cgu.0.rcgu.o"), 1),
        (format!("deps/host-{LIVE}.host.0f-cgu.1.rcgu.o"), 2),
        (format!("deps/host-{DEAD}.changed.first.rcgu.o"), 9),
    ] {
        write(&profile, &name, second);
    }
    assert_eq!(
        doomed(&profile),
        BTreeSet::from([
            format!("host-{LIVE}.unchanged.first.rcgu.o"),
            format!("host-{LIVE}.changed.first.rcgu.o"),
            format!("host-{DEAD}.changed.first.rcgu.o"),
        ])
    );
    fs::remove_dir_all(profile).unwrap();
}

/// Several incremental directories are of one crate. The one with a session from the live unit's
/// last compilation stays, whatever else the crate was built as before and after.
#[test]
fn incremental_state_stays_only_for_the_last_compilation_of_a_live_unit() {
    let profile = profile("incremental");
    for (name, second) in [
        (
            format!(".fingerprint/enco-host-{LIVE}/invoked.timestamp"),
            10,
        ),
        (format!("deps/enco_host-{LIVE}.d"), 20),
        (
            format!(".fingerprint/enco-host-{DEAD}/invoked.timestamp"),
            30,
        ),
        (format!("deps/enco_host-{DEAD}.d"), 40),
        ("incremental/enco_host-0used/s-earlier.lock".into(), 5),
        ("incremental/enco_host-0used/s-last.lock".into(), 11),
        ("incremental/enco_host-1before/s-last.lock".into(), 9),
        ("incremental/enco_host-2dead/s-last.lock".into(), 31),
        ("incremental/enco_core-3other/s-last.lock".into(), 11),
    ] {
        write(&profile, &name, second);
    }
    assert_eq!(
        doomed(&profile),
        BTreeSet::from([
            format!("enco_host-{DEAD}.d"),
            "enco_host-1before".into(),
            "enco_host-2dead".into(),
            "enco_core-3other".into(),
        ])
    );
    fs::remove_dir_all(profile).unwrap();
}

/// A file frees its bytes with its last link.
#[test]
fn bytes_are_freed_with_the_last_link_to_them() {
    let profile = profile("links");
    write(&profile, "one", 1);
    for link in ["two", "three"] {
        fs::hard_link(profile.join("one"), profile.join(link)).unwrap();
    }
    let mut freed = Freed::default();
    for (link, bytes) in [("one", 0), ("two", 0), ("three", 8)] {
        freed.add(&profile.join(link)).unwrap();
        assert_eq!(freed.bytes, bytes, "{link}");
    }
    assert_eq!(freed.files, 3);
    fs::remove_dir_all(profile).unwrap();
}

#[test]
fn unit_hashes_come_only_from_cargo_unit_names() {
    let hash = "065fc3cbb75ad8ea";
    for name in [
        format!("libenco_host-{hash}.rlib"),
        format!("enco_host-{hash}.d"),
        format!("integration-{hash}"),
        format!("wit-bindgen-rust-{hash}.01nw01cu.0kyvu9b.rcgu.o"),
    ] {
        assert_eq!(super::unit_hash(&name), Some(hash), "{name}");
    }
    for name in [
        "enco",
        ".cargo-lock",
        "enco_host-06bjmxettrzon",
        "serde-065FC3CBB75AD8EA.rlib",
        "serde-065fc3cbb75ad8e.rlib",
    ] {
        assert_eq!(super::unit_hash(name), None, "{name}");
    }
}
