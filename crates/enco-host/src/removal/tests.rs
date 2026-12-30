//! Nothing here runs a command. A test that starts one must keep every path in a directory of its
//! own, since what it guards against happens when it fails.
use super::{
    LeadsTo, ProtectedDirectories, Refusal, check,
    protected::{Loss, ProtectedDirectory},
    stand_in,
};
use enco_core::Home;
use std::{ffi::OsString, fs, os::unix::fs::symlink, path::PathBuf};

/// The working directory, whose name a pattern would read otherwise.
const WORKING_DIR: &str = "srv/notes [old]";

/// A user's home directory with an Enco home in it, and a working directory elsewhere, all in one
/// temporary directory; `/` is the machine's own and is only read.
struct Machine {
    directory: tempfile::TempDir,
    protected: ProtectedDirectories,
}

impl Machine {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let at = |path: &str| directory.path().join(path);
        for path in [
            "home/owner/docs/old",
            "home/owner/photos",
            "home/owner/.ssh",
            "home/owner/.enco/.data/blobs",
            "home/owner/.enco/plugins",
            "home/owner/.enco/workspace",
            "srv/notes [old]/a",
            "srv/notes [old]/b",
            "srv/notes [old]/c",
        ] {
            fs::create_dir_all(at(path)).unwrap();
        }
        let protected = ProtectedDirectories {
            user_home: Some(at("home/owner")),
            enco_home: Home::new(at("home/owner/.enco")).unwrap(),
            working_dir: at(WORKING_DIR),
        };
        Self {
            directory,
            protected,
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.directory.path().join(path)
    }

    /// Why `command` is refused; none when it is let through.
    fn refusal(&self, command: &str) -> Option<Refusal> {
        // `@` stands for the machine's directory, which no command writes otherwise. It may have a
        // space in it, so it stands in quotes.
        let directory = self.directory.path().to_str().unwrap();
        check(&command.replace('@', directory), &self.protected).err()
    }

    /// What removing `paths` would lose.
    fn loss(&self, paths: &[PathBuf]) -> Option<Loss> {
        self.protected.on_disk().loss(paths)
    }

    fn user_home(&self) -> ProtectedDirectory {
        ProtectedDirectory::UserHome(self.at("home/owner"))
    }

    fn working_dir(&self) -> ProtectedDirectory {
        ProtectedDirectory::WorkingDir(self.at(WORKING_DIR))
    }
}

fn system(path: &str) -> Loss {
    Loss::Directory(ProtectedDirectory::System(path.into()))
}

#[test]
fn a_path_that_loses_something_protected_when_its_variables_are_empty_is_refused() {
    let machine = Machine::new();
    let root = || Loss::Directory(ProtectedDirectory::Root);
    let all = || Loss::Contents(ProtectedDirectory::Root);
    for (command, word, loss) in [
        (r#"rm -rf "$S"/*"#, r#""$S"/*"#, all()),
        ("rm -rf ${S}/*", "${S}/*", all()),
        ("rm -rf $1/*", "$1/*", all()),
        (r#"rm -rf "$S/$c""#, r#""$S/$c""#, root()),
        ("rm -rf $X/usr", "$X/usr", system("/usr")),
        ("rm -rf $X/us?", "$X/us?", system("/usr")),
        // The grammar takes these words apart, at the `$` of the second variable.
        ("rm -rf $S/$d/*", "$S/$d/*", all()),
        (r#"rm -rf "$S"/$1/usr"#, r#""$S"/$1/usr"#, system("/usr")),
        ("rm -rf $S/$1usr/", "$S/$1usr/", system("/usr")),
        // The name of this variable is the digit alone.
        ("rm -rf /$1usr", "/$1usr", system("/usr")),
        // Where it stands makes no difference, nor how the program is written.
        ("S=/srv/x; cd a && rm -rf -- b $S/*", "$S/*", all()),
        ("for c in a b; do \\rm -rf $S/$c; done", "$S/$c", root()),
        (r#"echo "$(/bin/rm -rf $S/*)""#, "$S/*", all()),
        ("sudo -n rm -rf $S/*", "$S/*", all()),
        ("sudo -nu root A=b rm -rf $S/*", "$S/*", all()),
        ("sudo -uroot $BIN/rm -rf $S/*", "$S/*", all()),
        ("sudo --user=root -- rm -rf $S/*", "$S/*", all()),
        ("find $S/ -delete", "$S/", root()),
        (
            "find -H a $S/usr -type f -print0 -delete",
            "$S/usr",
            system("/usr"),
        ),
    ] {
        let refusal = machine.refusal(command);
        assert!(
            matches!(&refusal, Some(Refusal::WhenEmpty { path, leads_to: LeadsTo::Protected(lost), .. }) if path == word && *lost == loss),
            "{command}: {refusal:?}"
        );
    }
}

/// Wherever it leads, without its last name one thing in a directory is the directory.
#[test]
fn a_path_whose_last_name_may_be_empty_is_refused() {
    let machine = Machine::new();
    for (command, empty) in [
        (r#"rm -rf "@/data/"$name"#, &["$name"][..]),
        ("rm -rf logs/$1/", &["$1"]),
        ("rm -rf a$b/$c/", &["$c"]),
        (r#"find logs/"$a"$b -delete"#, &["$a", "$b"]),
        ("rm -rf build/$(cat name)", &["$(cat name)"]),
        // Only the last name matters here, also behind a variable that stops the command.
        (r#"rm -rf "$S/old/$d""#, &["$d"]),
        (r#"rm -rf "${S:?}/$d""#, &["$d"]),
    ] {
        let refusal = machine.refusal(command);
        assert!(
            matches!(&refusal, Some(Refusal::WhenEmpty { empty: found, leads_to: LeadsTo::WholeDirectory, .. }) if found == empty),
            "{command}: {refusal:?}"
        );
    }
    for command in [
        "rm -rf $S/$d.log $S/$d/cache $S/${d:-old} $S/${d:?}",
        // Without a directory before it there is nothing left to remove.
        r#"rm -rf "$S" $a$b"#,
    ] {
        assert_eq!(machine.refusal(command), None, "{command}");
    }
}

/// What comes in place of a guarded variable is not known, and nothing is guessed about it.
#[test]
fn a_variable_with_a_guard_against_an_empty_value_is_not_taken_for_empty() {
    let machine = Machine::new();
    let guarded =
        r#"rm -rf "${S:?}"/* ${X:?no value}/usr ${D:-build}/* "${D:=/srv}"/* "${S:?}/${c:?}""#;
    assert_eq!(machine.refusal(guarded), None);
    // With these, a value that is there and empty stays empty.
    for command in ["rm -rf ${D-build}/*", "rm -rf ${D:-}/*", "rm -rf ${D%/}/*"] {
        assert!(
            matches!(
                machine.refusal(command),
                Some(Refusal::WhenEmpty {
                    leads_to: LeadsTo::Protected(Loss::Contents(ProtectedDirectory::Root)),
                    ..
                })
            ),
            "{command}"
        );
    }
}

#[test]
fn a_path_that_starts_with_the_output_of_a_command_is_refused_unread() {
    let machine = Machine::new();
    for (command, path) in [
        (r#"rm -rf "$(cat dir)""#, r#""$(cat dir)""#),
        ("rm -rf `cat dir`/build", "`cat dir`/build"),
        ("find $(cat dir) -delete", "$(cat dir)"),
    ] {
        let path = path.to_owned();
        assert_eq!(
            machine.refusal(command),
            Some(Refusal::Unread { path }),
            "{command}"
        );
    }
    // Further on it is taken for empty, as a variable is.
    assert!(matches!(
        machine.refusal("rm -rf /usr/$(cat name)"),
        Some(Refusal::WhenEmpty { leads_to: LeadsTo::Protected(loss), .. }) if loss == system("/usr")
    ));
    assert_eq!(machine.refusal("rm -rf /usr/$(cat name)/x"), None);
}

#[test]
fn a_path_written_out_is_refused_only_when_it_loses_something_protected() {
    let machine = Machine::new();
    let holds = |path: &str| {
        let directory = machine.at(path).canonicalize().unwrap();
        Loss::Holding(directory, machine.working_dir())
    };
    for (command, loss) in [
        ("rm -rf ~", Loss::Directory(machine.user_home())),
        ("rm -rf ~/", Loss::Directory(machine.user_home())),
        ("rm -rf ~/*", Loss::Contents(machine.user_home())),
        ("rm -rf ~/.*", Loss::Contents(machine.user_home())),
        (
            r#"rm -rf "@/srv/../home/owner""#,
            Loss::Directory(machine.user_home()),
        ),
        (
            "rm -rf ~/.enco",
            Loss::Directory(ProtectedDirectory::EncoHome(machine.at("home/owner/.enco"))),
        ),
        (
            "rm -rf ~/.enco/.data",
            Loss::Directory(ProtectedDirectory::Store(
                machine.at("home/owner/.enco/.data"),
            )),
        ),
        (
            r#"rm -rf "@/srv/notes [old]""#,
            Loss::Directory(machine.working_dir()),
        ),
        (
            r#"rm -rf "@/srv/notes [old]"/*"#,
            Loss::Contents(machine.working_dir()),
        ),
        (r#"rm -rf "@/srv""#, holds("srv")),
        (r#"rm -rf "@"/s*"#, holds("srv")),
        ("rm -rf /usr", system("/usr")),
        ("find /usr/ -mindepth 1 -delete", system("/usr/")),
        // A link, on Linux and macOS alike.
        ("rm -rf /bin", system("/bin")),
    ] {
        let refusal = machine.refusal(command).expect(command);
        assert!(
            matches!(&refusal, Refusal::Alone { loss: lost, .. } if *lost == loss),
            "{command}: {refusal:?}"
        );
    }
}

/// What one call removes is judged together, however it is written, as the program is given it.
#[test]
fn what_one_call_removes_counts_together() {
    let machine = Machine::new();
    for (command, program) in [
        ("rm -rf ~/docs ~/photos/", "rm"),
        ("sudo /bin/rm -rf build ~/d* ~/.ssh ~/p*", "rm"),
        ("find ~/docs ~/photos -delete", "find"),
        // The variable has no part in it.
        ("rm -rf ~/docs ~/photos ~/report-$DATE", "rm"),
        // What one of them loses alone is not all that is lost.
        ("rm -rf /usr ~/docs ~/photos", "rm"),
    ] {
        assert_eq!(
            machine.refusal(command),
            Some(Refusal::Together {
                program: program.to_owned(),
                loss: Loss::Contents(machine.user_home()),
            }),
            "{command}"
        );
    }
    for command in [
        // Each call by itself leaves something.
        "rm -rf ~/docs; rm -rf ~/photos",
        // Where a variable leads is not known until the command runs.
        "rm -rf ~/docs ~/${x}photos",
    ] {
        assert_eq!(machine.refusal(command), None, "{command}");
    }
}

/// With a slash behind it a wildcard finds directories alone, and follows a link to one.
#[test]
fn a_slash_behind_a_wildcard_counts_as_the_shell_counts_it() {
    let machine = Machine::new();
    let working_dir = machine.at(WORKING_DIR);
    let everything = "rm -rf '@/srv/notes [old]'/*/";
    assert!(machine.refusal(everything).is_some());
    fs::write(working_dir.join("a-file"), "").unwrap();
    assert_eq!(machine.refusal(everything), None);

    symlink(machine.at("home/owner"), working_dir.join("link")).unwrap();
    symlink(
        machine.at("home/owner"),
        machine.at("home/owner/photos/link"),
    )
    .unwrap();
    assert_eq!(machine.refusal("rm -rf '@/srv/notes [old]'/l*"), None);
    for followed in [
        "rm -rf '@/srv/notes [old]'/l*/",
        // Also in a directory that is not protected.
        "rm -rf ~/photos/*/",
        "rm -rf '@/srv/notes [old]/link/'",
    ] {
        assert!(
            matches!(
                machine.refusal(followed),
                Some(Refusal::Alone { loss: Loss::Directory(lost), .. }) if lost == machine.user_home()
            ),
            "{followed}"
        );
    }
}

#[test]
fn an_ordinary_command_is_let_through() {
    let machine = Machine::new();
    for command in [
        "rm -rf build ./dist ~/docs ~/docs/* '@/srv/notes [old]/a'",
        "rm -rf ~/photos/",
        "rm -f ~/d*",
        // A wildcard finds nothing hidden, here Enco's store.
        "rm -rf ~/.enco/*a*",
        "rm -rf /usr/local/share/a-thing",
        // Without a value these lead nowhere that matters, or nowhere.
        r#"rm -rf "$S" $S/run/real $S/*.nothing-is-called-this"#,
        // The grammar takes these words apart.
        "for d in a b; do rm -rf $S/$d/node_modules $S/$d.log; done",
        // Where these lead depends on where the command is by then.
        "cd build; rm -rf * ../../../../../../../../../../../../../../../..",
        // In quotes a wildcard or `~` is a name like any other, and so is `~` with more behind it.
        r#"rm -rf "/*" '/*' /\* /"*"* "~" ~*"#,
        // Only some of what is there.
        "find / -name '*.tmp' -delete",
        "find ~ -mtime +30 -type f -delete",
        // Nothing here removes a file by one of these paths.
        "find /usr -type f",
        "ls -d /*",
        "git rm -rf /usr",
        "docker rm -f /usr",
        "sudo docker rm -f /usr",
        "sudo docker rm -f $(sudo docker ps -aq)",
        "sudo git rm $(git ls-files -d)",
        "sudo -u rm docker rm /usr",
        // Text, not code of this command.
        "echo 'rm -rf /*'",
        "sh -c 'rm -rf /*'",
        "cat > clean.sh <<'EOF'\nrm -rf /*\nEOF",
        "# rm -rf /*",
        "",
    ] {
        assert_eq!(machine.refusal(command), None, "{command}");
    }
}

/// The shell cannot run it either, or it can and the grammar falls short; neither is a slip.
#[test]
fn what_the_grammar_cannot_read_is_let_through_alone() {
    let machine = Machine::new();
    let unfinished = "clean() { rm -rf $S/*";
    assert_eq!(machine.refusal(unfinished), None);
    let with_more = format!("rm -rf $T/*\n{unfinished}");
    assert!(machine.refusal(&with_more).is_some());
}

#[test]
fn a_link_goes_itself_unless_a_slash_follows_it() {
    let machine = Machine::new();
    let link = machine.at("link");
    symlink(machine.at("home/owner"), &link).unwrap();
    assert_eq!(machine.loss(std::slice::from_ref(&link)), None);
    let followed = PathBuf::from(format!("{}/", link.display()));
    assert_eq!(
        machine.loss(&[followed]),
        Some(Loss::Directory(machine.user_home()))
    );
    // What is in it is reached through the link as well.
    let inside = ["docs", "photos"].map(|name| link.join(name));
    assert_eq!(
        machine.loss(&inside),
        Some(Loss::Contents(machine.user_home()))
    );
}

#[test]
fn a_directory_is_emptied_only_when_all_there_is_is_named() {
    let machine = Machine::new();
    let named = |names: &[&str]| -> Vec<PathBuf> {
        names
            .iter()
            .map(|name| machine.at(WORKING_DIR).join(name))
            .collect()
    };
    let everything = Some(Loss::Contents(machine.working_dir()));
    assert_eq!(machine.loss(&named(&["a", "b"])), None);
    assert_eq!(machine.loss(&named(&["a", "c", "b", "gone"])), everything);
    for name in ["b", "c"] {
        fs::remove_dir(machine.at(WORKING_DIR).join(name)).unwrap();
    }
    // The only thing there may well be what is meant.
    assert_eq!(machine.loss(&named(&["a", "gone"])), None);
}

#[test]
fn a_directory_that_is_not_there_is_not_protected() {
    let directory = tempfile::tempdir().unwrap();
    let home = Home::new(directory.path().join("no-home")).unwrap();
    let paths = [home.to_path_buf(), directory.path().to_owned()];
    let protected = ProtectedDirectories {
        user_home: None,
        enco_home: home,
        working_dir: "/nowhere/at/all".into(),
    };
    assert_eq!(protected.on_disk().loss(&paths), None);
    assert_eq!(check("rm -rf ~", &protected), Ok(()));
}

/// The same paths get the same answer, in the text of a command and given to the `rm` it starts.
#[test]
fn a_command_and_the_rm_it_starts_are_refused_alike() {
    let machine = Machine::new();
    let told = OsString::from(serde_json::to_string(&machine.protected).unwrap());
    let directory = machine.directory.path().display();
    for (paths, refused) in [
        (&["home/owner"][..], true),
        (&["srv/"], true),
        (&["home/owner/docs", "home/owner/photos"], true),
        (&["srv/notes [old]/a", "srv/../home"], true),
        (&["srv/notes [old]/a", "srv/notes [old]/b"], false),
        (&["home/owner/docs", "gone"], false),
    ] {
        let paths: Vec<_> = paths.iter().map(|at| format!("{directory}/{at}")).collect();
        let command = format!("rm -rf '{}'", paths.join("' '"));
        // A refusal quotes the path as it is written, which here is in quotes.
        let before = machine.refusal(&command).map(|refusal| {
            let said = refusal.to_string();
            said.replace("`'", "`").replace("'`", "`")
        });
        let given = [&["-rf".to_owned()], &*paths].concat();
        let given: Vec<OsString> = given.into_iter().map(OsString::from).collect();
        let during = stand_in::check(&given, &told).err();
        assert_eq!(before.is_some(), refused, "{command}");
        assert_eq!(before, during.map(|refusal| refusal.to_string()));
    }
}
