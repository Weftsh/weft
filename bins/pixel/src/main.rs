//! `weft-pixel <folder>`: puts the X pixel whose ID the `WEFT_X_PIXEL_ID` environment variable names into
//! the folder's pages (decision 2578), with the one implementation the agent's builds use
//! (`weft_os::pixel`), so a site built by a workflow — weft.sh's own, whose pipeline is GitHub Actions —
//! carries the pixel without its source ever holding it. It is its own bin, not a part of the gate
//! runner: the runner may depend on nothing, so it can always build and judge the tree.
//!
//! No ID, or an empty one: nothing is put in, and the command still succeeds, saying so. A site whose
//! pixel is not set up yet still deploys; the pixel is a marketing extra, never a gate. An ID that is
//! not one X gives is a mistake somebody made on purpose, so it fails, as it fails a build.

use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The variable that names the pixel's ID, the same name a project sets for its builds.
const VARIABLE: &str = "WEFT_X_PIXEL_ID";

fn main() {
    let folder = std::env::args().nth(1);
    let id = std::env::var(VARIABLE).ok();
    match put(folder.as_deref(), id.as_deref()) {
        Ok(()) => {}
        Err(error) => {
            eprintln!("weft-pixel: {error}");
            std::process::exit(1);
        }
    }
}

fn put(folder: Option<&str>, id: Option<&str>) -> Result<()> {
    let Some(folder) = folder else {
        return Err("weft-pixel takes the folder of pages to put the pixel in".into());
    };
    let id = id.unwrap_or_default();
    if id.trim().is_empty() {
        println!("{VARIABLE} is not set: no X pixel is put in {folder}");
        return Ok(());
    }
    if !weft_os::pixel::is_id(&id) {
        return Err(format!("{VARIABLE} is not a pixel ID X gives (letters, digits, - and _)").into());
    }
    let put = weft_os::pixel::inject(Path::new(folder), &id, &weft_domain::never_served)?;
    println!(
        "the X pixel is in {} of {folder}'s pages ({} already carried it, {} have no </head> and were left \
         as they were)",
        put.added, put.already, put.no_head
    );
    Ok(())
}

#[cfg(test)]
#[path = "pixel_tests.rs"]
mod tests;
