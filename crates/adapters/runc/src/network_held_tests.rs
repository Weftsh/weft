//! What is said of a pasta that makes no network, with `sh` in its place.

use super::*;

/// What `held` says of `script`, run as pasta is and given `limit`. A `sleep` it starts would be the holder, so a
/// script that hangs becomes one instead.
fn never_held(script: &str, limit: Duration) -> String {
    let errors = Errors::make().unwrap();
    let mut pasta = Command::new("sh");
    pasta.args(["-c", script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(errors.file().unwrap());
    let mut pasta = std::os::unix::process::CommandExt::process_group(&mut pasta, 0).spawn().unwrap();
    let said = held(&mut pasta, &errors, limit).unwrap_err();
    drop(weft_os::wait_within(&mut pasta, Duration::ZERO));
    said
}

#[test]
fn a_network_not_made_in_time_is_told_with_what_pasta_had_said() {
    let script = "echo 'Failed to open /dev/net/tun' >&2; exec sleep 60";
    let said = never_held(script, Duration::from_millis(500));
    assert_eq!(said, "pasta never made its network: Failed to open /dev/net/tun");
    assert_eq!(never_held("exec sleep 60", Duration::from_millis(500)), "pasta never made its network");
}

#[test]
fn a_pasta_that_ends_is_told_with_what_it_said() {
    let said = never_held("echo 'No such option' >&2; exit 1", QUICK);
    assert_eq!(said, "pasta could not make its network (exit status: 1): No such option");
}
