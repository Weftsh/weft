//! What a container may not ask the kernel for (decision 0188): the parts of the kernel most local exploits of the
//! last years went through, which an app, a build or a one-off command has no use for. Everything else is allowed,
//! as before; a container has no capabilities anyway, so what needs one is refused by the kernel itself.
//!
//! - **New user namespaces** (`unshare` or `clone` with `CLONE_NEWUSER`): inside one, a process is root of its own
//!   namespaces and reaches netfilter, mounts and more that its server's root alone should. Refused with `EPERM`, as a
//!   kernel that allows none answers: Chrome and bubblewrap then run without their sandbox, as they do in Docker.
//! - **`clone3`**, whose flags are in memory a filter cannot read, answers `ENOSYS`, so the C library makes the same
//!   thread or process with `clone`, whose flags it can (Docker does the same).
//! - **io_uring**, which CRIU cannot save either; **eBPF**; **the kernel's keyrings**; **`userfaultfd`**, which
//!   exploits use to hold the kernel still; and **`perf_event_open`**. Each answers `ENOSYS`, as a kernel built without
//!   it does, so a program that can do without it goes on: Node's libuv, for one, opens no ring and goes on.
//!
//! Under gVisor (decision 0107) an app's calls reach gVisor's own kernel, not the server's, and runsc applies none of
//! this; the server's kernel is behind gVisor's.

use serde_json::{Value, json};

const ENOSYS: u32 = 38;
const EPERM: u32 = 1;

/// `CLONE_NEWUSER`: with it refused, every other new namespace needs a capability no container has.
const CLONE_NEWUSER: u64 = 0x1000_0000;

/// The calls that answer as though this kernel had none of them.
pub(crate) const ABSENT: [&str; 10] = [
    "io_uring_setup",
    "io_uring_enter",
    "io_uring_register",
    "bpf",
    "keyctl",
    "add_key",
    "request_key",
    "userfaultfd",
    "perf_event_open",
    "clone3",
];

/// The profile every container is given.
pub(crate) fn profile() -> Value {
    let new_user_namespace = |name: &str| {
        json!({
            "names": [name],
            "action": "SCMP_ACT_ERRNO",
            "errnoRet": EPERM,
            "args": [{"index": 0, "value": CLONE_NEWUSER, "valueTwo": CLONE_NEWUSER, "op": "SCMP_CMP_MASKED_EQ"}]
        })
    };
    json!({
        "defaultAction": "SCMP_ACT_ALLOW",
        "syscalls": [
            {"names": ABSENT, "action": "SCMP_ACT_ERRNO", "errnoRet": ENOSYS},
            new_user_namespace("unshare"),
            new_user_namespace("clone"),
        ]
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn answers_io_uring_as_a_kernel_without_it_which_criu_cannot_save_and_node_goes_on_without() {
        let profile = super::profile();
        assert_eq!(profile["defaultAction"], "SCMP_ACT_ALLOW");
        let absent = &profile["syscalls"][0];
        assert_eq!((&absent["action"], &absent["errnoRet"]), (&json!("SCMP_ACT_ERRNO"), &json!(38)));
        let names = absent["names"].as_array().unwrap();
        for call in ["io_uring_setup", "io_uring_enter", "io_uring_register"] {
            assert!(names.contains(&json!(call)), "{call}");
        }
    }
}
