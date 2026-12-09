//! Jekyll and Middleman sites (decision 0158). Bundler's install stands in for itself: the site's `vercel.json` names an
//! install that leaves a `jekyll` in vendor/bin, as `bundle install` does with Vercel's settings, and that `jekyll`
//! builds the site's index into `_site`, as the real one builds a site, once it has checked it was given those settings.

use cucumber::given;
use serde_json::json;

use crate::world::Weft;

/// The `jekyll` Bundler's install would leave in vendor/bin: it builds the site only with Vercel's settings for Bundler.
const JEKYLL: &str = "#!/bin/sh\n\
    test \"$BUNDLE_PATH\" = vendor/bundle || { echo \"BUNDLE_PATH is $BUNDLE_PATH\"; exit 3; }\n\
    case \"$GEM_HOME\" in */vendor/bundle/ruby/3.3.0) ;; *) echo \"GEM_HOME is $GEM_HOME\"; exit 4 ;; esac\n\
    mkdir -p _site && cp index.md _site/index.html\n";

#[given(regex = r#"^the repository (\S+) is a Jekyll site whose index says "([^"]+)"$"#)]
fn a_jekyll_site(world: &mut Weft, repo: String, says: String) {
    let install = format!(
        "mkdir -p vendor/bin && printf '%s' '{JEKYLL}' > vendor/bin/jekyll && chmod +x vendor/bin/jekyll"
    );
    let files = vec![
        ("_config.yml".to_owned(), "title: Notes\n".to_owned()),
        ("index.md".to_owned(), says),
        ("vercel.json".to_owned(), json!({ "installCommand": install }).to_string()),
    ];
    world.repository = Some((repo, files));
}
