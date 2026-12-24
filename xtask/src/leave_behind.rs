//! What a CI job that failed leaves as an artifact, which on a public repository anyone may read: no file that holds
//! what looks like a credential (`secret_shapes`), however short a life it had. Such a file goes, and the log says
//! which it was; the others stay, so a page that showed a key costs only its own file.

use std::path::Path;

use crate::Result;
use crate::secret_shapes;

/// Takes every file with a credential out of `dir`, and says which. No `dir` is nothing to leave: the job failed
/// before it wrote one.
pub(crate) fn clean(root: &Path, dir: Option<&str>) -> Result {
    let dir =
        root.join(dir.ok_or("name the folder the job leaves: `leave-behind web/dashboard/test-results`")?);
    if !dir.exists() {
        println!("no {}: nothing is left behind", dir.display());
        return Ok(());
    }
    let mut files = Vec::new();
    listed(&dir, "", &mut files)?;
    for file in &files {
        let path = dir.join(file);
        // A link is taken away unread: the upload would follow it, out of the folder.
        let linked = path.symlink_metadata()?.is_symlink();
        let problems = if linked {
            vec![format!("{file}: is a link")]
        } else {
            secret_shapes::found(&dir, std::slice::from_ref(file))
        };
        if !problems.is_empty() {
            std::fs::remove_file(&path)?;
            println!("not left behind: {}", problems.join("; "));
        }
    }
    println!("{} files read in {}", files.len(), dir.display());
    Ok(())
}

/// Every file and link under `dir`, named from the folder it began in.
fn listed(dir: &Path, below: &str, files: &mut Vec<String>) -> Result {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name =
            entry.file_name().into_string().map_err(|name| format!("{}: not UTF-8", name.display()))?;
        let name = format!("{below}{name}");
        if entry.file_type()?.is_dir() {
            listed(&entry.path(), &format!("{name}/"), files)?;
        } else {
            files.push(name);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "leave_behind_tests.rs"]
mod tests;
