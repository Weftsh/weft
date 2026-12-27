//! Makes the list of migrations from the files in `migrations/`, by number, for `src/migrate.rs` to run. Nobody writes it:
//! two branches that each add a migration would both have to change it, and a file it lacked would never run.

use std::error::Error;
use std::fmt::Write as _;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=migrations");
    let folder = Path::new(&std::env::var("CARGO_MANIFEST_DIR")?).join("migrations");
    let mut migrations = Vec::new();
    for entry in std::fs::read_dir(&folder)? {
        let path = entry?.path();
        let file = path.file_name().and_then(|name| name.to_str()).ok_or("a migration's name is not text")?;
        let (number, name) = file
            .strip_suffix(".sql")
            .and_then(|stem| stem.split_once('_'))
            .and_then(|(number, name)| Some((number.parse::<i32>().ok()?, name.to_owned())))
            .ok_or_else(|| format!("migrations/{file} is not named `NNNN_words.sql`"))?;
        migrations.push((number, name, path));
    }
    migrations.sort();
    let mut list = "&[\n".to_owned();
    for (number, name, path) in migrations {
        writeln!(list, "    ({number}, {name:?}, include_str!({path:?})),")?;
    }
    list.push_str("]\n");
    Ok(std::fs::write(Path::new(&std::env::var("OUT_DIR")?).join("migrations.rs"), list)?)
}
