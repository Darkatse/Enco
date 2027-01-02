//! The Cargo caches in which the homes of these tests build plugins.
//!
//! A home keeps such caches in its `.data`, but a test's home is new every time. It is linked to
//! caches that stay instead: one set for each scenario, so that builds do not wait for each other.
//! Every set begins as a copy of one in which the dependencies are compiled. Compiled for all
//! scenarios at the same time, they would take the tests past their deadlines.
use super::copy_directory;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
};
use tempfile::TempDir;

/// The plugins that tests build; a scaffolded one depends on what the fixture does.
const PLUGINS: [&str; 2] = ["plugins/test-fixture", "plugins/openai-compatible"];
/// The files that decide which dependencies those have, and what compiles them.
const DECISIVE: [&str; 7] = [
    "rust-toolchain.toml",
    "sdk/Cargo.toml",
    "sdk/Cargo.lock",
    "plugins/test-fixture/Cargo.toml",
    "plugins/test-fixture/Cargo.lock",
    "plugins/openai-compatible/Cargo.toml",
    "plugins/openai-compatible/Cargo.lock",
];
/// The caches of one set, by their names in `.data`: for components, and for manuals.
const CACHES: [&str; 2] = ["target", "target-doc"];

/// The directory of all sets: `dependencies` is the one they are copied from, which holds a copy of
/// the decisive files as well, and `scenarios` has the others.
static SETS: LazyLock<PathBuf> = LazyLock::new(|| {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sets = repository.join("target/plugin-tests");
    let dependencies = sets.join("dependencies");
    let unchanged = DECISIVE.iter().all(|file| {
        let current = fs::read(repository.join(file)).unwrap();
        fs::read(dependencies.join(file)).is_ok_and(|compiled| compiled == current)
    });
    if !unchanged {
        for outdated in [&dependencies, &sets.join("scenarios")] {
            if outdated.exists() {
                fs::remove_dir_all(outdated).unwrap();
            }
        }
        // It gets its name once it is complete.
        fs::create_dir_all(&sets).unwrap();
        let compiled = compile_dependencies(&repository, &sets);
        fs::rename(compiled.keep(), dependencies).unwrap();
    }
    sets
});

/// Link the home at `root`, which has its `.data`, to the Cargo caches of `scenario`.
pub fn link_cargo_caches(root: &Path, scenario: &str) {
    for cache in CACHES {
        let own = SETS.join("scenarios").join(scenario).join(cache);
        if !own.exists() {
            copy_directory(&SETS.join("dependencies").join(cache), &own);
        }
        let own = own.canonicalize().unwrap();
        std::os::unix::fs::symlink(own, root.join(".data").join(cache)).unwrap();
    }
}

/// Compile the plugin `name` of the home at `root`, which is linked to its caches.
///
/// When Enco builds it next, it is compiled already. So a test that waits for a Run which builds it
/// waits for the Run, and not for however long the machine takes to compile.
pub fn compile_plugin(root: &Path, name: &str) {
    // Cargo tells packages apart by their paths, and Enco gives it the one that no link is in.
    let package = root.join("plugins").join(name).canonicalize().unwrap();
    compile(&package, &root.join(".data"));
}

/// A set in a new directory of `sets`, in which the dependencies of all plugins are compiled.
fn compile_dependencies(repository: &Path, sets: &Path) -> TempDir {
    let set = TempDir::new_in(sets).unwrap();
    // The packages have nothing but the docs their lints ask for: only what they depend on is worth
    // compiling.
    for package in ["sdk"].into_iter().chain(PLUGINS) {
        let source = set.path().join(package).join("src");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("lib.rs"), "//! Stands in for the package.\n").unwrap();
    }
    for file in DECISIVE {
        fs::copy(repository.join(file), set.path().join(file)).unwrap();
    }
    for plugin in PLUGINS {
        compile(&set.path().join(plugin), set.path());
    }
    set
}

/// Compile the plugin at `package` in the caches in `set` as Enco compiles it. Cargo takes from a
/// cache only what was compiled with the same options.
fn compile(package: &Path, set: &Path) {
    let [components, manuals] = CACHES;
    for (stage, option, cache) in [
        ("clippy", "--release", components),
        ("build", "--release", components),
        ("doc", "--no-deps", manuals),
    ] {
        let output = Command::new("cargo")
            .current_dir(package)
            .args([stage, "--lib", option, "--target", "wasm32-wasip2"])
            .arg("--target-dir")
            .arg(set.join(cache))
            .env("CARGO_NET_OFFLINE", "true")
            .envs((stage == "doc").then_some(("RUSTC_BOOTSTRAP", "1")))
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "cargo {stage}: {said}");
    }
}
