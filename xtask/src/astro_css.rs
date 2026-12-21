//! Dead Astro scoped CSS: a selector in a scoped `<style>` that names a tag, class or id absent from
//! that `.astro` file's own static template never matches. Astro stamps `data-astro-cid-*` only on
//! nodes written in the template, so client-built DOM (and child-component / slot nodes) need
//! `:global(...)`. Caught twice on weft.sh tools (vercel-json-check, then vercel-calculator / #59).

#[path = "astro_css_markup.rs"]
mod astro_css_markup;
#[path = "astro_css_selectors.rs"]
mod astro_css_selectors;

use std::collections::BTreeSet;
use std::path::Path;

use astro_css_markup::{Inventory, find_open_tag, line_of, skip_close_tag, template_markup};
use astro_css_selectors::dead_in_css;

const SITE_SRC: &str = "web/site/src/";

/// Scoped `<style>` selectors under `web/site/src/` that cannot match the file's static markup.
pub(crate) fn violations(root: &Path, files: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for file in files.iter().filter(|f| f.starts_with(SITE_SRC) && f.ends_with(".astro")) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        found.extend(check_source(file, &text));
    }
    found
}

/// Problems in one `.astro` source; `path` is only for messages (and tests).
pub(crate) fn check_source(path: &str, source: &str) -> Vec<String> {
    let inventory = Inventory::from_markup(&template_markup(source));
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for style in scoped_styles(source) {
        for hit in dead_in_css(&style.css) {
            if inventory.has(&hit.token) {
                continue;
            }
            let line = style.start_line + line_of(&style.css, hit.at) - 1;
            let token = hit.token;
            if !seen.insert((line, token.clone())) {
                continue;
            }
            found.push(format!(
                "{path}:{line}: scoped selector `{token}` is not in this file's static template, so Astro's \
                 scoped `<style>` never matches it (dynamically created DOM, or a child component / slot, lacks \
                 `data-astro-cid-*`). Wrap the dynamic part in `:global(...)`, e.g. `.side :global(li)`."
            ));
        }
    }
    found
}

struct StyleBlock {
    start_line: usize,
    css: String,
}

fn scoped_styles(source: &str) -> Vec<StyleBlock> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = find_open_tag(source, from, "style") {
        let after_name = open + "<style".len();
        let Some(gt) = source[after_name..].find('>') else { break };
        let gt = after_name + gt;
        let attrs = &source[after_name..gt];
        let css_start = gt + 1;
        let css_end = skip_close_tag(source, open, "style");
        let close_at = css_end.saturating_sub("</style>".len());
        from = css_end;
        if attrs.contains("is:global") || attrs.contains("is:inline") {
            continue;
        }
        out.push(StyleBlock {
            start_line: line_of(source, css_start),
            css: source.get(css_start..close_at).unwrap_or("").to_owned(),
        });
    }
    out
}

#[cfg(test)]
#[path = "astro_css_tests.rs"]
mod tests;
