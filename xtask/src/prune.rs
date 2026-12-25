//! `cargo xtask prune` deletes compiled outputs no gate build uses, so the target directories
//! shrink and the next gate stays warm. Cargo names the gate's units as prune replays its builds,
//! doctests included; outputs only other builds use, like `cargo run -p enco`'s, are rebuilt on
//! demand. Of a unit the gate uses, what an earlier compilation left goes too. Run it while nothing
//! else builds.

use crate::progress::{Progress, human, status};
use anyhow::{Context, Result, bail};
use cargo_metadata::{Message, Metadata};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    fs,
    io::Write,
    ops::RangeInclusive,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

/// Warm Cargo caches of the application tests' source scenarios; see their `build_target`.
const SCENARIOS: &str = "target/plugin-tests";

/// Delete, or with `dry_run` only measure, what the gate no longer uses, and report its size.
pub fn run(metadata: &[Metadata], dry_run: bool) -> Result<()> {
    let live = live(metadata)?;
    // Absolute, as Cargo reports the outputs it hard-links out of `deps`.
    let root = std::env::current_dir()?;
    let scenarios = root.join(SCENARIOS);
    let mut doomed = Vec::new();
    for profile in profiles(&root.join("target"), 3)?
        .into_iter()
        .chain(profiles(&root.join("evals/runner/target"), 2)?)
        .filter(|profile| !profile.starts_with(&scenarios))
    {
        stale(&profile, &live, &mut doomed)?;
    }
    let temporary = temporary()?;
    for scenario in entries(&scenarios)? {
        if is_directory(&scenario)? {
            abandoned(&scenario, &temporary, &mut doomed)?;
        }
    }
    let (files, bytes) = remove(&doomed, dry_run)?;
    let summary = format!("{files} files, {} total", human(bytes));
    if dry_run {
        status("Summary", &format!("{summary}; --dry-run removed nothing"))
    } else {
        status("Removed", &summary)
    }
}

#[derive(Default)]
struct Live {
    /// The hash Cargo appends to every compiled file of a unit the gate builds.
    units: HashSet<String>,
    /// Outputs Cargo reports by a plain name: binaries and cdylibs it hard-links out of `deps`.
    /// Keyed with `_` for `-`, since `deps` names a binary by its crate name.
    uplifted: HashMap<PathBuf, PathBuf>,
}

/// Replay the gate's builds and collect every unit Cargo reports, fresh or rebuilt.
fn live(metadata: &[Metadata]) -> Result<Live> {
    // `cargo xtask` first builds this binary, whose dependencies no other gate build shares.
    let mut xtask = super::command("cargo");
    xtask.args(["build", "--package", "xtask"]);
    let mut builds = vec![xtask];
    builds.extend(super::testing::builds(metadata));
    builds.extend(super::clippy_builds());
    builds.extend(super::factory::PLUGINS.map(|(name, _)| super::factory_build(name)));
    builds.extend(super::manual::builds(metadata)?);
    let mut live = Live::default();
    let mut progress = Progress::new("Inspecting", builds.len());
    for (index, build) in builds.iter().enumerate() {
        let line = super::command_line(build);
        let output = json(build)
            .output()
            .with_context(|| format!("running {line}"))?;
        if !output.status.success() {
            progress.finish()?;
            std::io::stderr().write_all(&output.stderr)?;
            bail!("{line} failed; prune keeps only what passing builds use");
        }
        for message in Message::parse_stream(output.stdout.as_slice()) {
            if let Message::CompilerArtifact(artifact) = message? {
                for path in artifact.filenames {
                    if let Some(hash) = path.file_name().and_then(unit_hash) {
                        live.units.insert(hash.to_owned());
                    } else if let Some(name) = path.file_name() {
                        let key = path.with_file_name(name.replace('-', "_"));
                        live.uplifted.insert(key.into(), path.into());
                    }
                }
            }
        }
        progress.tick(index + 1)?;
    }
    progress.finish()?;
    Ok(live)
}

/// The same build reporting its units as JSON. The flag goes before `--`, after which Cargo
/// passes arguments on to the compiler.
fn json(build: &Command) -> Command {
    let args: Vec<&OsStr> = build.get_args().collect();
    let split = args
        .iter()
        .position(|arg| *arg == "--")
        .unwrap_or(args.len());
    let mut json = Command::new(build.get_program());
    json.args(&args[..split])
        .arg("--message-format=json")
        .args(&args[split..]);
    for (key, value) in build.get_envs() {
        match value {
            Some(value) => json.env(key, value),
            None => json.env_remove(key),
        };
    }
    json
}

/// What `profile` holds that no unit of the gate uses.
fn stale(profile: &Path, live: &Live, doomed: &mut Vec<PathBuf>) -> Result<()> {
    let deps = entries(&profile.join("deps"))?;
    let mut linked = HashSet::new();
    for path in &deps {
        if let Some(hash) = uplifted(path, profile, live)? {
            linked.insert(hash.to_owned());
        }
    }
    let is_live = |hash: &str| live.units.contains(hash) || linked.contains(hash);
    unused(profile, deps, is_live, doomed)
}

/// What `profile`, whose `deps` are given, holds that no unit `is_live` accepts uses: the files of
/// the other units, objects a later compilation replaced, and incremental state no live unit has.
/// Fingerprints stay: they are small, and rustdoc's units report no hash.
fn unused(
    profile: &Path,
    deps: Vec<PathBuf>,
    is_live: impl Fn(&str) -> bool,
    doomed: &mut Vec<PathBuf>,
) -> Result<()> {
    let (live, dead): (Vec<_>, Vec<_>) = deps
        .into_iter()
        .partition(|path| name(path).and_then(unit_hash).is_none_or(&is_live));
    doomed.extend(dead);
    doomed.extend(replaced(&live)?);
    let compiled = last_compiled(profile, &live)?;
    for directory in entries(&profile.join("incremental"))? {
        let Some((krate, _)) = name(&directory).and_then(|name| name.rsplit_once('-')) else {
            continue;
        };
        let compiled = compiled.get(krate).map_or(&[][..], Vec::as_slice);
        if !has_session_of(&directory, compiled)? {
            doomed.push(directory);
        }
    }
    Ok(())
}

/// The object files among `deps` that a later compilation of the same unit replaced.
///
/// On macOS a unit's objects stay in `deps`, for they hold its debug information, and the names an
/// incremental compilation gives them differ each time, so nothing overwrites the last ones:
/// <https://github.com/rust-lang/rust/issues/161824>. An object that did not change is a hard link
/// with its earlier time. So of two compilations the later one has the newest object, and when it
/// changed none, both stay.
fn replaced(deps: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut objects = Vec::new();
    // The time of the newest object: of each compilation, and of each unit.
    let (mut compilations, mut units) = (HashMap::new(), HashMap::new());
    for path in deps {
        let Some((unit, compilation)) = name(path).and_then(compilation) else {
            continue;
        };
        let written = modified(path)?;
        let newest = compilations.entry((unit, compilation)).or_insert(written);
        *newest = written.max(*newest);
        let newest = units.entry(unit).or_insert(written);
        *newest = written.max(*newest);
        objects.push((path, unit, compilation));
    }
    Ok(objects
        .into_iter()
        .filter(|&(_, unit, compilation)| compilations[&(unit, compilation)] < units[unit])
        .map(|(path, ..)| path.clone())
        .collect())
}

/// When each unit in `deps` was last compiled, by its crate: from when Cargo started the compiler
/// until that wrote the unit's dep-info.
fn last_compiled(
    profile: &Path,
    deps: &[PathBuf],
) -> Result<HashMap<String, Vec<RangeInclusive<SystemTime>>>> {
    let fingerprints = entries(&profile.join(".fingerprint"))?;
    let fingerprints: HashMap<_, _> = fingerprints
        .iter()
        .filter_map(|path| Some((unit_hash(name(path)?)?, path)))
        .collect();
    let mut compiled: HashMap<_, Vec<_>> = HashMap::new();
    for path in deps {
        let Some((krate, hash)) = name(path)
            .and_then(|name| name.strip_suffix(".d"))
            .and_then(|unit| unit.rsplit_once('-'))
        else {
            continue;
        };
        if let Some(fingerprint) = fingerprints.get(hash) {
            let started = modified(&fingerprint.join("invoked.timestamp"))?;
            compiled
                .entry(krate.to_owned())
                .or_default()
                .push(started..=modified(path)?);
        }
    }
    Ok(compiled)
}

/// Whether a session in the incremental directory `directory` started in one of `compiled`, the
/// compilations of its crate. Cargo does not tell which unit the hash in its name stands for, and a
/// crate has a directory for every selection of packages and features it was ever built with.
fn has_session_of(directory: &Path, compiled: &[RangeInclusive<SystemTime>]) -> Result<bool> {
    for path in entries(directory)? {
        // The compiler creates a session's lock as the session starts.
        if path.extension() == Some(OsStr::new("lock")) {
            let started = modified(&path)?;
            if compiled.iter().any(|compiled| compiled.contains(&started)) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The hash of a `deps` file that is the same file as an output Cargo reported by its plain name.
fn uplifted<'a>(path: &'a Path, profile: &Path, live: &Live) -> Result<Option<&'a str>> {
    let Some((name, hash)) = name(path).and_then(|name| Some((name, unit_hash(name)?))) else {
        return Ok(None);
    };
    let plain = profile.join(name.replacen(&format!("-{hash}"), "", 1).replace('-', "_"));
    let Some(reported) = live.uplifted.get(&plain) else {
        return Ok(None);
    };
    // A hard link shares its size and modification time; a stale build's output does not.
    let (linked, reported) = (fs::metadata(path)?, fs::metadata(reported)?);
    Ok(
        (linked.len() == reported.len() && linked.modified()? == reported.modified()?)
            .then_some(hash),
    )
}

/// Units whose crate root lies in a test's temporary home, which the next run builds from a new
/// path, and the build logs of past runs. A dep-info file names its outputs through that home
/// too, so only its first source decides.
fn abandoned(scenario: &Path, temporary: &[String], doomed: &mut Vec<PathBuf>) -> Result<()> {
    for profile in profiles(scenario, 2)? {
        let deps = entries(&profile.join("deps"))?;
        let mut dead = HashSet::new();
        for path in deps
            .iter()
            .filter(|path| path.extension() == Some(OsStr::new("d")))
        {
            let info = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
            let info = String::from_utf8_lossy(&info);
            let root = info
                .lines()
                .next()
                .and_then(|line| line.split_once(": "))
                .and_then(|(_, sources)| sources.split_whitespace().next());
            if root.is_some_and(|root| temporary.iter().any(|prefix| root.starts_with(prefix))) {
                dead.extend(name(path).and_then(unit_hash).map(str::to_owned));
            }
        }
        unused(&profile, deps, |hash| !dead.contains(hash), doomed)?;
    }
    doomed.extend(entries(&scenario.join("logs"))?);
    Ok(())
}

/// The system temporary directory as tests and their daemons may spell it.
fn temporary() -> Result<Vec<String>> {
    let spelled = std::env::temp_dir();
    let resolved = spelled
        .canonicalize()
        .context("resolving the temporary directory")?;
    Ok([spelled, resolved]
        .iter()
        .map(|path| path.join("").to_string_lossy().into_owned())
        .collect())
}

/// The 16 hexadecimal digits Cargo appends to every compiled file of a unit, as in
/// `libserde-0123456789abcdef.rlib` or `serde-0123456789abcdef.0abc.rcgu.o`.
fn unit_hash(name: &str) -> Option<&str> {
    let (_, hash) = name.split('.').next()?.rsplit_once('-')?;
    (hash.len() == 16
        && hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
    .then_some(hash)
}

/// The unit and the compilation an object file is of, by its name, as in
/// `serde-0123456789abcdef.599z3kdwbiaealoj4xvkezbmj.06v5t3w.rcgu.o`; none for an object that every
/// compilation gives the same name, as in `serde-0123456789abcdef.serde.f2cb-cgu.0.rcgu.o`.
fn compilation(name: &str) -> Option<(&str, &str)> {
    let mut parts = name.strip_suffix(".rcgu.o")?.split('.');
    let (unit, _, compilation) = (parts.next()?, parts.next()?, parts.next()?);
    parts.next().is_none().then_some((unit, compilation))
}

/// Cargo profile directories, such as `debug` or `wasm32-wasip2/release`, at most `depth` below.
fn profiles(dir: &Path, depth: usize) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    if depth == 0 {
        return Ok(found);
    }
    for path in entries(dir)? {
        if !is_directory(&path)? {
            continue;
        }
        if path.join(".fingerprint").is_dir() {
            found.push(path);
        } else {
            found.extend(profiles(&path, depth - 1)?);
        }
    }
    Ok(found)
}

fn entries(dir: &Path) -> Result<Vec<PathBuf>> {
    match fs::read_dir(dir) {
        Ok(read) => read.map(|entry| Ok(entry?.path())).collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error).with_context(|| format!("reading {}", dir.display())),
    }
}

fn metadata(path: &Path) -> Result<fs::Metadata> {
    fs::symlink_metadata(path).with_context(|| format!("reading {}", path.display()))
}

fn is_directory(path: &Path) -> Result<bool> {
    Ok(metadata(path)?.is_dir())
}

fn modified(path: &Path) -> Result<SystemTime> {
    Ok(metadata(path)?.modified()?)
}

fn name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

/// Delete, or with `dry_run` only measure, each path; returns the files they held and the bytes
/// that frees.
fn remove(doomed: &[PathBuf], dry_run: bool) -> Result<(u64, u64)> {
    let label = if dry_run { "Measuring" } else { "Removing" };
    let mut progress = Progress::new(label, doomed.len());
    let mut freed = Freed::default();
    for (index, path) in doomed.iter().enumerate() {
        freed.add(path)?;
        if !dry_run {
            let removed = if is_directory(path)? {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
            removed.with_context(|| format!("removing {}", path.display()))?;
        }
        progress.tick(index + 1)?;
    }
    progress.finish()?;
    Ok((freed.files, freed.bytes))
}

/// What deleting some paths frees.
#[derive(Default)]
struct Freed {
    files: u64,
    bytes: u64,
    /// The links to a file with several that are not among the paths, by its device and inode. The
    /// compiler links objects it reuses, and the last link holds the bytes.
    links: HashMap<(u64, u64), u64>,
}

impl Freed {
    /// Add what is under `path`, counting a symbolic link itself and following none.
    fn add(&mut self, path: &Path) -> Result<()> {
        let metadata = metadata(path)?;
        if metadata.is_dir() {
            return entries(path)?.iter().try_for_each(|entry| self.add(entry));
        }
        self.files += 1;
        let file = (metadata.dev(), metadata.ino());
        let links = self.links.entry(file).or_insert(metadata.nlink());
        *links -= 1;
        if *links == 0 {
            self.bytes += metadata.len();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
