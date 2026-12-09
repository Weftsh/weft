use super::*;

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect()
}

#[test]
fn builds_with_the_version_its_variable_names() {
    let zola = ProgramAsk::of(SiteProgram::Zola).resolve(&env(&[("ZOLA_VERSION", "0.19.1")])).unwrap();
    assert_eq!(zola.to_string(), "Zola 0.19.1");
    let hugo = ProgramAsk::of(SiteProgram::Hugo).resolve(&env(&[("HUGO_VERSION", " v0.139.0 ")])).unwrap();
    assert_eq!(hugo.version, Version::new(0, 139, 0));
}

#[test]
fn builds_with_vercels_default_when_nothing_names_one() {
    let blank = env(&[("ZOLA_VERSION", ""), ("HUGO_VERSION", "  ")]);
    assert_eq!(ProgramAsk::of(SiteProgram::Zola).resolve(&blank).unwrap().version, Version::new(0, 13, 0));
    assert_eq!(ProgramAsk::of(SiteProgram::Hugo).resolve(&[]).unwrap().version, Version::new(0, 58, 2));
}

#[test]
fn the_last_value_of_a_variable_wins_as_the_build_sees_it() {
    let both = env(&[("ZOLA_VERSION", "0.17.2"), ("ZOLA_VERSION", "0.19.1")]);
    assert_eq!(ProgramAsk::of(SiteProgram::Zola).resolve(&both).unwrap().version, Version::new(0, 19, 1));
}

#[test]
fn a_rebuild_takes_the_release_it_ran_on_whatever_the_variables_say_now() {
    let ran = ProgramVersion { program: SiteProgram::Hugo, version: Version::new(0, 120, 4) };
    let now = env(&[("HUGO_VERSION", "0.139.0")]);
    assert_eq!(ran.ask().resolve(&now).unwrap(), ran);
}

#[test]
fn refuses_a_version_that_is_not_three_numbers_and_says_which_variable() {
    let error = ProgramAsk::of(SiteProgram::Hugo).resolve(&env(&[("HUGO_VERSION", "latest")])).unwrap_err();
    assert_eq!(
        error.to_string(),
        "HUGO_VERSION is `latest`, which is not a version: Weft reads a release as three numbers, as 0.19.1"
    );
    let long = "9".repeat(500);
    let error = ProgramAsk::of(SiteProgram::Zola).resolve(&env(&[("ZOLA_VERSION", &long)])).unwrap_err();
    assert_eq!(error.value.len(), 64, "a long value is cut short in the build's log");
}

#[test]
fn a_variable_alone_asks_for_its_program_hugo_first() {
    assert_eq!(
        ProgramAsk::named_by(&env(&[("ZOLA_VERSION", "0.19.1")])),
        Some(ProgramAsk::of(SiteProgram::Zola))
    );
    let both = env(&[("ZOLA_VERSION", "0.19.1"), ("HUGO_VERSION", "0.139.0")]);
    assert_eq!(ProgramAsk::named_by(&both), Some(ProgramAsk::of(SiteProgram::Hugo)));
    assert_eq!(ProgramAsk::named_by(&env(&[("HUGO_VERSION", "")])), None);
    assert_eq!(ProgramAsk::named_by(&[]), None);
}

#[test]
fn names_hugos_archives_extended_first_by_every_name_hugo_gave_them() {
    let x86 = SiteProgram::Hugo.archives(Version::new(0, 58, 2), Arch::X86_64);
    assert_eq!(
        x86,
        [
            "hugo_extended_0.58.2_linux-amd64.tar.gz",
            "hugo_extended_0.58.2_Linux-64bit.tar.gz",
            "hugo_0.58.2_linux-amd64.tar.gz",
            "hugo_0.58.2_Linux-64bit.tar.gz",
        ]
    );
    let arm = SiteProgram::Hugo.archives(Version::new(0, 139, 0), Arch::Aarch64);
    assert_eq!(arm[0], "hugo_extended_0.139.0_linux-arm64.tar.gz");
    assert!(arm.contains(&"hugo_0.139.0_Linux-ARM64.tar.gz".to_owned()));
}

#[test]
fn names_zolas_archive_for_the_servers_processor() {
    let version = Version::new(0, 19, 1);
    assert_eq!(
        SiteProgram::Zola.archives(version, Arch::X86_64),
        ["zola-v0.19.1-x86_64-unknown-linux-gnu.tar.gz"]
    );
    assert_eq!(
        SiteProgram::Zola.archives(version, Arch::Aarch64),
        ["zola-v0.19.1-aarch64-unknown-linux-gnu.tar.gz"]
    );
}

#[test]
fn reads_and_writes_as_its_program_in_lowercase() {
    let ran = ProgramVersion { program: SiteProgram::Zola, version: Version::new(0, 19, 1) };
    let json = serde_json::to_value(ran).unwrap();
    assert_eq!(json, serde_json::json!({ "program": "zola", "version": "0.19.1" }));
    assert_eq!(serde_json::from_value::<ProgramVersion>(json).unwrap(), ran);
    assert_eq!(SiteProgram::from_program("hugo"), Some(SiteProgram::Hugo));
    assert_eq!(SiteProgram::from_program("node"), None);
    assert_eq!(SiteProgram::Zola.repository(), "getzola/zola");
}
