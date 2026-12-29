//! Commands run against an image's filesystem, on a system's (decision 0158), and with the programs a project's
//! dependencies installed: real containers, run as root as `builds_tests.rs`'s are.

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
        reach: &[],
        services: None,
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
        reach: &[],
        services: None,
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
        reach: &[],
        services: None,
    };
    assert!(fixture.runner.run(&spec).unwrap_err().reason.contains("is not in its checkout"));
}

/// As Ruby's builds run (decision 0158): the system's filesystem is the whole root, read-only, with none of the server's
/// programs or settings; the checkout at `/weft/build`, its home and the toolchain are there as for any build, its
/// programs found on the standard `PATH`, and the system's own variables (its locale) win over the agent's.
#[test]
fn runs_a_build_on_a_systems_filesystem_with_its_checkout_home_and_toolchain_and_none_of_the_servers() {
    let fixture = fixture();
    let checkout = fixture.checkout("rev_1");
    let script = |path: &Path, body: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    };
    let system = fixture.dir.path().join("systems/ruby/rootfs");
    crate::image::tests::image_of("/bin/sh", &system);
    script(&system.join("usr/local/bin/ruby"), "echo ruby 3.3.14");
    // Anyone may write here but for the system being read-only.
    std::fs::set_permissions(
        system.join("usr/local/bin"),
        std::os::unix::fs::PermissionsExt::from_mode(0o777),
    )
    .unwrap();
    script(&checkout.join("vendor/bin/jekyll"), "echo jekyll in \"$(pwd)\"");
    let toolchain = fixture.dir.path().join("toolchains/node/22.11.0");
    script(&toolchain.join("bin/node"), "echo node 22.11.0");
    let home = fixture.dir.path().join("cache/prj_1/home");
    std::fs::create_dir_all(&home).unwrap();
    let env = [
        ("LANG".to_owned(), "C.UTF-8".to_owned()),
        ("GEM_HOME".to_owned(), checkout.join("vendor/bundle/ruby/3.3.0").display().to_string()),
    ];
    let programs = [checkout.join("vendor/bin")];
    let spec = CommandSpec {
        command: "ruby; jekyll; node; echo \"$LANG $GEM_HOME $HOME\"; echo made > vendor/made; echo kept > \"$HOME/kept\"; (echo x > /usr/local/bin/x) 2>/dev/null || echo read-only; test -e /etc/weft || echo no-etc-weft; test -e /usr/bin/env || echo none-of-the-servers-programs",
        dir: &checkout,
        checkout: &checkout,
        env: &env,
        timeout: Duration::from_secs(30),
        output: None,
        wrapper: None,
        home: Some(&home),
        image_root: None,
        system_root: Some(&system),
        toolchain: &[toolchain],
        programs: &programs,
        reach: &[],
        services: None,
    };
    let outcome = fixture.runner.run(&spec).unwrap();
    assert!(outcome.succeeded, "{}", outcome.output_tail);
    assert_eq!(
        outcome.output_tail,
        format!(
            "ruby 3.3.14\njekyll in /weft/build\nnode 22.11.0\nC.UTF-8 /weft/build/vendor/bundle/ruby/3.3.0 {}\n\
             read-only\nno-etc-weft\nnone-of-the-servers-programs",
            home.display()
        )
    );
    assert_eq!(std::fs::read_to_string(checkout.join("vendor/made")).unwrap(), "made\n");
    assert_eq!(std::fs::read_to_string(home.join("kept")).unwrap(), "kept\n");
    assert!(
        !system.join("usr/local/bin/x").exists(),
        "the system is every such build's, and none may change it"
    );
    assert_eq!(fixture.left(), Vec::<String>::new());
}
