//! weft.sh's tools give a visitor commands to paste (`web/site/src/tools`). Their own test holds what they give for one
//! of each kind of file to `site_tools.txt`, and this one holds each line of it to what `weft` takes: an option that is
//! not there, and a name Weft keeps for itself, which the control plane refuses once the commands before it have run.

use clap::Parser;
use weft_domain::{EnvName, ProjectSlug};

use crate::Cli;

const GIVEN: &str = include_str!("site_tools.txt");

#[test]
fn takes_every_command_the_sites_tools_give() {
    assert!(GIVEN.lines().count() > 10, "{GIVEN}");
    for command in GIVEN.lines() {
        let words: Vec<&str> = command.split(' ').collect();
        if let Err(error) = Cli::try_parse_from(&words) {
            panic!("`{command}` does not parse: {error}");
        }
        match words.as_slice() {
            ["weft", "projects", "create", name, ..] => drop(ProjectSlug::parse(name).unwrap()),
            ["weft", "env", "set", _, name, ..] => drop(EnvName::parse(name).unwrap()),
            _ => {}
        }
    }
}
