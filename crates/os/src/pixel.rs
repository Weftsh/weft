//! The X pixel put into a site's pages (decision 2578): X's base snippet, with a pixel ID in its
//! `twq('config', ...)` line, inserted before the `</head>` of every `.html` file under a folder. One
//! implementation with two callers, so the two can never drift: the agent, which puts it in what a build
//! leaves (a project's `WEFT_X_PIXEL_ID` variable), and `cargo xtask pixel`, which puts it in a site a
//! workflow built (weft.sh's own, whose pipeline is GitHub Actions).
//!
//! A file that already carries the snippet for the ID is left as it is, so a second pass changes nothing. A
//! file with no `</head>` is left and counted. Nothing is followed or written through a link, and the walk
//! never goes into a folder the caller says is never served: the caller names those, as the list is the
//! router's (decision 0145), not the operating system's. The counts are all a log is told: never the ID,
//! which is a public name once a page carries it, but no log needs it to say what was done.

use std::path::{Path, PathBuf};

/// What a pass over a folder's pages did, for a caller's log line: counts only, never the ID.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Put {
    /// Pages the snippet was put in.
    pub added: usize,
    /// Pages that already carried it for this ID, left as they were.
    pub already: usize,
    /// Pages with no `</head>` to put it before, left as they were.
    pub no_head: usize,
}

/// Whether `id` is a pixel ID X gives: letters, digits, `-` and `_`, and not empty. Anything else would
/// break out of the snippet's quoted line, or name nothing at X.
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// X's base snippet for the pixel `id`, as its Events Manager gives it for a pixel (X's help, "Conversion
/// tracking for websites"): the `twq` loader, then the one line that names the pixel.
pub fn snippet(id: &str) -> String {
    format!(
        "<!-- X Pixel base code -->\n\
         <script>\n\
         !function(e,t,n,s,u,a){{e.twq||(s=e.twq=function(){{s.exe?s.exe.apply(s,arguments):s.queue.push(arguments);}},\
         s.version='1.1',s.queue=[],u=t.createElement(n),u.async=!0,u.src='https://static.ads-twitter.com/uwt.js',\
         a=t.getElementsByTagName(n)[0],a.parentNode.insertBefore(u,a))}}(window,document,'script');\n\
         twq('config','{id}');\n\
         </script>\n\
         <!-- End X Pixel base code -->"
    )
}

/// What putting the snippet in one page does to it.
#[derive(Debug, PartialEq, Eq)]
pub enum Page {
    /// The page with the snippet in it.
    Added(Vec<u8>),
    /// The page already carried the snippet for this ID.
    Already,
    /// The page has no `</head>` to put the snippet before.
    NoHead,
}

/// Puts the snippet for `id` in `page`, before its `</head>`: the match is on the tag, in any case, with
/// nothing or white space before its `>`.
pub fn inject_page(page: &[u8], id: &str) -> Page {
    let config = format!("twq('config','{id}')");
    if page.windows(config.len()).any(|window| window == config.as_bytes()) {
        return Page::Already;
    }
    let Some(at) = head_close(page) else { return Page::NoHead };
    let mut put = Vec::with_capacity(page.len() + 512);
    put.extend_from_slice(&page[..at]);
    put.extend_from_slice(snippet(id).as_bytes());
    put.push(b'\n');
    put.extend_from_slice(&page[at..]);
    Page::Added(put)
}

/// The byte index of a page's `</head>`, in any case, or none where the page has none.
fn head_close(page: &[u8]) -> Option<usize> {
    const TAG: &[u8] = b"</head";
    let mut from = 0;
    while let Some(found) = page[from..]
        .windows(TAG.len())
        .position(|window| window.iter().zip(TAG).all(|(b, t)| b.eq_ignore_ascii_case(t)))
    {
        let at = from + found;
        let mut end = at + TAG.len();
        while page.get(end).is_some_and(|b| b.is_ascii_whitespace()) {
            end += 1;
        }
        if page.get(end) == Some(&b'>') {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// Puts the snippet for `id` in every `.html` file under `dir`, and says what was done. `never` names the
/// path segments the walk does not go into, the caller's own list of what is never served. A `dir` that is
/// not there has no pages: nothing is done, and that is not an error, as a build that leaves no output
/// folder has none to put a pixel in.
pub fn inject(dir: &Path, id: &str, never: &dyn Fn(&str) -> bool) -> Result<Put, String> {
    let mut put = Put::default();
    if !dir.is_dir() {
        return Ok(put);
    }
    let mut todo = vec![dir.to_path_buf()];
    while let Some(folder) = todo.pop() {
        let mut entries: Vec<PathBuf> = Vec::new();
        let read =
            std::fs::read_dir(&folder).map_err(|e| format!("cannot read {}: {e}", folder.display()))?;
        for entry in read {
            let entry = entry.map_err(|e| format!("cannot read {}: {e}", folder.display()))?;
            entries.push(entry.path());
        }
        entries.sort();
        for path in entries {
            // The type of the path itself, never of what a link on it leads to: a link is left alone, as
            // the build hooks leave one (decision 0147), so nothing is written outside the folder.
            let kind = std::fs::symlink_metadata(&path).map(|meta| meta.file_type());
            let Ok(kind) = kind else { continue };
            if kind.is_dir() {
                let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
                if name.as_deref().is_some_and(never) {
                    continue;
                }
                todo.push(path);
            } else if kind.is_file() && is_html(&path) {
                put_page(&path, id, &mut put)?;
            }
        }
    }
    Ok(put)
}

fn is_html(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
}

fn put_page(path: &Path, id: &str, put: &mut Put) -> Result<(), String> {
    let page = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    match inject_page(&page, id) {
        Page::Added(bytes) => {
            std::fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            put.added += 1;
        }
        Page::Already => put.already += 1,
        Page::NoHead => put.no_head += 1,
    }
    Ok(())
}

#[cfg(test)]
#[path = "pixel_tests.rs"]
mod tests;
