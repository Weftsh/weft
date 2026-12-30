use super::*;
use crate::gates::has_tool;
use crate::own_tree::whole;
use crate::temp_folder::TempFolder;

/// What a container test leaves when it is killed: a process with a session and an environment of its own, in a cgroup,
/// a folder with something of the machine's mounted in it, and the one in /tmp that a starting pasta prints to; and the
/// same of a second process, which the test started from itself. Each says its cgroup and those folders once it has them.
const TEST: &str = r#"
root=/sys/fs/cgroup; [ -e $root/cgroup.controllers ] || root=$root/memory
at=$root/weft-tests/service-$$-0
mkdir -p $at/app $TMPDIR/weft-made-$$-0/own
mount --bind "$1" $TMPDIR/weft-made-$$-0/own
pasta=/tmp/weft-pasta-$(od -An -tx1 -N16 /dev/urandom | tr -d ' \n')
mkdir $pasta
setsid env -i sh -c 'echo $$ >"$1"/app/cgroup.procs; echo "$@"; exec sleep 600 >/dev/null 2>"$3"/errors' \
    sh $at $TMPDIR/weft-made-$$-0 $pasta &
[ -z "$2" ] || sh "$0" "$1" &
wait
"#;

/// How root is had here; none on a laptop whose sudo asks for a password.
fn root_here() -> Option<AsRoot> {
    if Command::new("id").arg("-u").output().unwrap().stdout.trim_ascii() == b"0" {
        return Some(AsRoot::Already);
    }
    if has_tool("sudo", &["-n", "true"]) {
        return Some(AsRoot::Under(containers::SUDO));
    }
    assert!(std::env::var_os("CI").is_none(), "CI's runners have sudo without a password");
    eprintln!("  LEFT OUT: sudo asks for a password here");
    None
}

/// `words` as root, with what it said on its first lines, one for each of `lines`; it goes on until it is ended.
fn said(as_root: &AsRoot, words: &[&str], lines: usize) -> (Child, Vec<String>) {
    let sudo = if let AsRoot::Under(sudo) = as_root { sudo } else { "" };
    let mut words = sudo.split_whitespace().chain(words.iter().copied());
    let mut child = Command::new(words.next().unwrap()).args(words).stdout(Stdio::piped()).spawn().unwrap();
    let out = BufReader::new(child.stdout.take().unwrap());
    let said: Vec<String> = out.lines().take(lines).map(|line| line.unwrap()).collect();
    assert_eq!(said.len(), lines, "{said:?}");
    (child, said)
}

/// Whether a process is in the cgroup `at`, which has one in its `app` until it is ended.
fn runs(at: &str) -> bool {
    std::fs::read_to_string(Path::new(at).join("app/cgroup.procs")).is_ok_and(|ids| !ids.trim().is_empty())
}

/// What each `TEST` made: its cgroup and its folders.
fn made(lines: &[String]) -> Vec<Vec<String>> {
    lines.iter().map(|line| line.split(' ').map(str::to_owned).collect()).collect()
}

#[test]
fn nothing_of_a_run_is_left_and_what_others_run_beside_it_is_not_touched() {
    let Some(as_root) = root_here() else { return };
    let dir = TempFolder::new("held");
    let (test, own) = (dir.join("test.sh"), dir.join("own"));
    std::fs::write(&test, TEST).unwrap();
    std::fs::create_dir(&own).unwrap();
    std::fs::write(own.join("kept"), "the machine's own").unwrap();
    let (test, own) = (test.to_str().unwrap(), own.to_str().unwrap());

    let [mut held, mut other] = [(); 2].map(|()| Held::under(whole(), &as_root).unwrap());
    let start = |held: &Held| {
        // The runner has the `sudo` in it already.
        let words: Vec<&str> = held.runner.1.split_whitespace().chain(["sh", test, own, "again"]).collect();
        let (_, lines) = said(&AsRoot::Already, &words, 2);
        made(&lines)
    };
    let (ours, others) = (start(&held), start(&other));
    // Somebody else's, made while the run goes on and in no run at all.
    let elsewhere = format!("TMPDIR={}", dir.display());
    let (_, nobodys) = said(&as_root, &["env", &elsewhere, "sh", test, own], 1);
    let nobodys = made(&nobodys);
    assert!(ours.iter().chain(&others).chain(&nobodys).all(|made| runs(&made[0])));

    held.note().unwrap();
    // As the stop at the limit ends it: only the note knows by now that what is named after it is the run's.
    let itself = ours[1][0].split('-').rev().nth(1).unwrap();
    let (mut killed, _) = said(&as_root, &["kill", "-KILL", itself], 0);
    assert!(killed.wait().unwrap().success());
    held.end().unwrap();
    let there = |made: &[Vec<String>]| made.iter().flatten().filter(|at| Path::new(at).exists()).count();
    let all = |made: &[Vec<String>]| made.iter().filter(|made| runs(&made[0])).count();
    let (gone, stay) = (there(&ours), (there(&others), all(&others), there(&nobodys), all(&nobodys)));
    let kept = std::fs::read_to_string(dir.join("own/kept"));

    // Before anything is held against it, so that this test leaves nothing either.
    other.end().unwrap();
    let ends = "for id in $(cat \"$1/app/cgroup.procs\"); do kill -9 $id; done; umount \"$2\"/own; \
                until rmdir \"$1/app\" \"$1\"; do sleep 0.1; done 2>/dev/null; rm -r \"$2\" \"$3\"";
    let [at, folder, pasta] = &nobodys[0][..] else { panic!("{nobodys:?}") };
    let (mut ended, _) = said(&as_root, &["sh", "-c", ends, "sh", at, folder, pasta], 0);
    assert!(ended.wait().unwrap().success());
    assert_eq!((gone, stay), (0, (6, 2, 3, 1)), "{ours:?} {others:?} {nobodys:?}");
    assert_eq!(kept.unwrap(), "the machine's own");
    assert_eq!(there(&others), 0);
}

/// The runtime contract asks as the agent's user, who may make a folder in `/tmp` and so in the run's own.
#[test]
fn a_test_that_is_not_root_for_a_while_may_write_to_its_temp_folder_as_to_tmp() {
    let Some(as_root) = root_here() else { return };
    let mut held = Held::under(whole(), &as_root).unwrap();
    let agent = ["setpriv", "--reuid=65534", "--regid=65534", "--clear-groups", "sh", "-c"];
    let makes = "mkdir \"$TMPDIR/images\" && echo \"$TMPDIR/images\"";
    let words: Vec<&str> = held.runner.1.split_whitespace().chain(agent).chain([makes]).collect();
    let (mut child, made) = said(&AsRoot::Already, &words, 1);
    assert!(child.wait().unwrap().success());
    assert!(Path::new(&made[0]).is_dir());
    held.end().unwrap();
    assert!(!Path::new(&made[0]).exists());
}

#[test]
fn a_test_that_needs_what_this_machine_has_not_is_refused_by_name_with_what_is_missing() {
    let test = |name: &str| (containers::CRATE.to_owned(), name.to_owned());
    let all = [
        test("snapshot::with_criu::saves"),
        test("delegation::on_systemd::with_runsc::holds"),
        test("runtime::tests::runs"),
    ];
    let refused = refuse(all.iter(), &nothing).unwrap_err().to_string();
    assert_eq!(
        refused,
        "weft-adapter-runc snapshot::with_criu::saves does not run here: no such thing\n\
         weft-adapter-runc delegation::on_systemd::with_runsc::holds does not run here: no such thing\n\
         weft-adapter-runc delegation::on_systemd::with_runsc::holds does not run here: no such thing"
    );
    refuse(all.iter(), &|_| Ok(())).unwrap();
    refuse(all[2..].iter(), &nothing).unwrap();
}

#[test]
fn the_changes_tests_that_need_what_a_machine_has_not_are_left_out_by_name_and_red_in_ci() {
    let test = |name: &str| (containers::CRATE.to_owned(), name.to_owned());
    let (saves, runs) = (test("snapshot::with_criu::saves"), test("runtime::tests::runs"));
    let batch = || Batch {
        of: super::super::Of::Tests,
        selected: Vec::new(),
        listed: BTreeSet::from([saves.clone(), runs.clone()]),
        programs: Vec::new(),
        env: Vec::new(),
        runner: None,
        held: None,
    };
    let mut last = Vec::new();
    let left = able(batch(), Mode::Local, &nothing, &mut last).unwrap();
    assert_eq!(left.listed, BTreeSet::from([runs.clone()]));
    assert_eq!(left.selected, selection(std::slice::from_ref(&runs)));
    let named = "weft-adapter-runc snapshot::with_criu::saves does not run here: no such thing";
    assert_eq!(last, [format!("left out: {named}")]);
    let red = able(batch(), Mode::Ci, &nothing, &mut Vec::new()).err().unwrap();
    assert_eq!(red.to_string(), named);
    assert_eq!(able(batch(), Mode::Ci, &|_| Ok(()), &mut Vec::new()).unwrap().listed.len(), 2);
}

fn nothing(_: containers::Can) -> std::result::Result<(), String> {
    Err("no such thing".to_owned())
}
