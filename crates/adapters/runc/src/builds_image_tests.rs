//! Commands run against an image's filesystem, and with the programs a project's dependencies installed: real
//! containers, run as root as `builds_tests.rs`'s are.

use super::tests::fixture;
use super::*;

/// As Vercel's builds have them: a program a dependency installed, at the top of the workspace the app is in, runs by
/// its name alone in the container, which is shown the checkout at `/weft/build` (decision 0156).
#[test]
fn runs_a_program_the_dependencies_installed_by_its_name_alone() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let bin = checkout.join("node_modules/.bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("storybook"), "#!/bin/sh\necho storybook 7.6.20 in \"$(pwd)\"\n").unwrap();
    std::fs::set_permissions(bin.join("storybook"), std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .unwrap();
    let dir = checkout.join("app");
    let programs = weft_ports::dependency_programs(&dir, &checkout);
    let spec = CommandSpec {
        command: "storybook",
        dir: &dir,
        checkout: &checkout,
        env: &[],
        timeout: Duration::from_secs(30),
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        system_root: None,
        toolchain: &[],
        programs: &programs,
    };
    let outcome = fixture.runner.run(&spec).unwrap();
    assert!(outcome.succeeded, "{}", outcome.output_tail);
    assert_eq!(outcome.output_tail, "storybook 7.6.20 in /weft/build/app");
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn runs_a_command_against_an_image_with_its_filesystem_as_the_root_and_none_of_the_servers() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let root = checkout.join(".weft-image/rootfs");
    crate::image::tests::image_of("/bin/sh", &root);
    // An image of its own `/usr`, as one whose libraries are there has (`ldd` names them there on Ubuntu 26.04).
    std::fs::create_dir_all(root.join("usr/lib")).unwrap();
    let dir = root.join("app");
    std::fs::create_dir_all(&dir).unwrap();
    let env = [("PATH".to_owned(), "/bin".to_owned()), ("GREETING".to_owned(), "hello".to_owned())];
    let spec = CommandSpec {
        command: "echo \"$GREETING from $(pwd)\"; echo made > here.txt; test -e /usr/bin/env || echo none-of-the-servers-programs; test -e /etc/weft || echo no-etc-weft; test -e /package.json || echo no-checkout",
        dir: &dir,
        checkout: &checkout,
        env: &env,
        timeout: Duration::from_secs(30),
        output: None,
        wrapper: None,
        home: None,
        image_root: Some(&root),
        system_root: None,
        toolchain: &[],
        programs: &[],
    };
    let outcome = fixture.runner.run(&spec).unwrap();
    assert!(outcome.succeeded, "{}", outcome.output_tail);
    assert_eq!(
        outcome.output_tail,
        "hello from /app\nnone-of-the-servers-programs\nno-etc-weft\nno-checkout"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("here.txt")).unwrap(),
        "made\n",
        "its copy is its own to change"
    );
    assert_eq!(fixture.left(), Vec::<String>::new());
}

#[test]
fn refuses_an_image_root_outside_its_checkout() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let elsewhere = fixture.dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let spec = CommandSpec {
        command: "true",
        dir: &elsewhere,
        checkout: &checkout,
        env: &[],
        timeout: Duration::from_secs(30),
        output: None,
        wrapper: None,
        home: None,
        image_root: Some(&elsewhere),
        system_root: None,
        toolchain: &[],
        programs: &[],
    };
    assert!(fixture.runner.run(&spec).unwrap_err().reason.contains("is not in its checkout"));
}
