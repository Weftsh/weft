//! Hugo and Zola from their GitHub releases (decision 0157), published in the scenario's mirror as GitHub lays them
//! out, each checked as the scenario says. Each program stands in for itself: it builds the site's
//! `content/_index.md` into `public/index.html`, as the real one builds a site into `public`.

use cucumber::{given, then};
use weft_adapter_toolchains::mirror::Checked;
use weft_domain::{ProgramVersion, SiteProgram, Version};

use crate::world::Weft;

#[given(
    regex = r"^(Hugo|Zola) (\S+) is published on GitHub, (with its sums|with GitHub's digest|with a sum Weft pins|with no digest and no sum Weft pins)$"
)]
fn a_program_is_published(world: &mut Weft, program: String, version: String, checked: String) {
    let program = if program == "Hugo" { SiteProgram::Hugo } else { SiteProgram::Zola };
    let release = ProgramVersion { program, version: Version::parse(&version).unwrap() };
    let checked = match checked.as_str() {
        "with its sums" => Checked::Sums,
        "with GitHub's digest" => Checked::Digest,
        "with a sum Weft pins" => Checked::Pin,
        _ => Checked::Nothing,
    };
    let stand_in = format!(
        "#!/bin/sh\n# {release}'s stand-in: builds the site's index, as {} builds a site into public.\n\
         mkdir -p public && cp content/_index.md public/index.html\n",
        program.program()
    );
    let published = super::runtimes::published(world);
    let mirror = published.mirror.lock().unwrap();
    let pin = mirror.program(release, super::runtimes::arch(), stand_in.as_bytes(), checked, false).unwrap();
    if let Some(pin) = pin {
        published.pins.lock().unwrap().push_str(&format!("{pin}\n"));
    }
}

/// A site with no package.json: its config, as Vercel's detector reads it, and the index its program builds.
#[given(regex = r#"^the repository (\S+) is a (Hugo|Zola) site whose index says "([^"]+)"$"#)]
fn a_site(world: &mut Weft, repo: String, program: String, says: String) {
    let config = if program == "Hugo" {
        ("hugo.toml", "baseURL = 'https://example.org/'\ntitle = 'Docs'\n")
    } else {
        ("config.toml", "base_url = \"https://example.org\"\ntitle = \"Blog\"\n")
    };
    let files = vec![(config.0.to_owned(), config.1.to_owned()), ("content/_index.md".to_owned(), says)];
    world.repository = Some((repo, files));
}

#[then(regex = r"^the server keeps no (Hugo|Zola) (\S+)$")]
fn keeps_no_program(world: &mut Weft, program: String, version: String) {
    let data = world.agent_data.as_ref().expect("no server is connected");
    let folder = data.path().join("toolchains").join(program.to_lowercase());
    assert!(!folder.join(&version).exists(), "{program} {version} is kept");
    let left = std::fs::read_dir(&folder).into_iter().flatten().count();
    assert_eq!(left, 0, "something half-fetched is left in {}", folder.display());
}
