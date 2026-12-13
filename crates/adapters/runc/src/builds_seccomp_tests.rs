//! What a container may not ask the kernel for (decision 0188), tried from inside one: real containers, run as root as
//! `builds_tests.rs`'s are. A build is where code nobody at the team read runs (a dependency's install script).

use std::time::Duration;

use super::tests::fixture;

/// Asks the kernel for each refused call with arguments it would refuse anyway, and prints the answer: `ok`, or the
/// error's name. Then makes a user namespace both ways, and a thread and a process as a program does.
const PROBE: &str = r#"
import ctypes, errno, os, platform, subprocess, threading
libc = ctypes.CDLL(None, use_errno=True)
NR = {
    "x86_64": {"keyctl": 250, "add_key": 248, "request_key": 249, "bpf": 321, "userfaultfd": 323,
               "perf_event_open": 298, "clone3": 435, "io_uring_setup": 425, "clone": 56},
    "aarch64": {"keyctl": 219, "add_key": 217, "request_key": 218, "bpf": 280, "userfaultfd": 282,
                "perf_event_open": 241, "clone3": 435, "io_uring_setup": 425, "clone": 220},
}[platform.machine()]
def call(name, *args):
    ctypes.set_errno(0)
    answer = libc.syscall(ctypes.c_long(NR[name]), *[ctypes.c_long(a) for a in args])
    if answer == 0 and name == "clone":
        os._exit(0)
    if answer > 0 and name == "clone":
        os.waitpid(answer, 0)
    return errno.errorcode.get(ctypes.get_errno(), "?") if answer == -1 else "ok"
print("keyctl", call("keyctl", 0, -3, 0))
print("add_key", call("add_key", 0, 0, 0, 0, -3))
print("request_key", call("request_key", 0, 0, 0, -3))
print("bpf", call("bpf", 5, 0, 0))
print("userfaultfd", call("userfaultfd", 0))
print("perf_event_open", call("perf_event_open", 0, 0, -1, -1, 0))
print("clone3", call("clone3", 0, 0))
print("io_uring_setup", call("io_uring_setup", 1, 0))
print("clone", call("clone", 0x10000000 | 17, 0, 0, 0, 0))
try:
    os.unshare(os.CLONE_NEWUSER)
    print("unshare ok")
except OSError as error:
    print("unshare", errno.errorcode[error.errno])
thread = threading.Thread(target=lambda: None)
thread.start()
thread.join()
print("thread ok")
print("process", "ok" if subprocess.run(["true"]).returncode == 0 else "failed")
"#;

#[test]
fn a_build_makes_no_user_namespace_nor_the_riskiest_calls_yet_starts_threads_and_processes() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    std::fs::write(checkout.join("probe.py"), PROBE).unwrap();
    let outcome = fixture.run_in(&checkout, "python3 -I probe.py", Duration::from_secs(30));
    assert!(outcome.succeeded, "{}", outcome.output_tail);
    let answers: Vec<&str> = outcome.output_tail.lines().collect();
    let absent = ["keyctl", "add_key", "request_key", "bpf", "userfaultfd", "perf_event_open", "clone3"];
    let expected: Vec<String> = absent
        .iter()
        .chain(&["io_uring_setup"])
        .map(|call| format!("{call} ENOSYS"))
        .chain(["clone EPERM", "unshare EPERM", "thread ok", "process ok"].map(str::to_owned))
        .collect();
    assert_eq!(answers, expected);
}
