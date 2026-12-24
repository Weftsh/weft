//! Where made images and the originals fetched for them are kept (decision 0022): `<data>/image-cache/<project>/
//! <revision>/`, a file each, held together to [`BOUNDS`]. Past them the oldest go: a visitor picks the image, the width
//! and the quality, and each choice is one more file.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use weft_domain::ImageFormat;

use crate::file_body::FileBody;
use crate::whole;

/// How much is kept, of every app on the server together.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bounds {
    pub(crate) files: usize,
    pub(crate) bytes: u64,
    /// The folder is looked over once this much more has been kept: what it may hold past `bytes` for a while.
    pub(crate) every: u64,
}

/// A gigabyte, of the ten a server has at the least, and few enough files to look over in a moment.
pub(crate) const BOUNDS: Bounds =
    Bounds { files: 20_000, bytes: 1024 * 1024 * 1024, every: 64 * 1024 * 1024 };

/// What a file takes of the disk at the least, however short it is.
const BLOCK: u64 = 4096;

/// The images kept under one folder, by any router: what an earlier one kept, and what the agent brought back from the
/// team's bucket (decision 0106), count as this one's do.
#[derive(Debug)]
pub(crate) struct KeptImages {
    bounds: Bounds,
    /// What was kept since the folder was last looked over; nothing is known of it before the first look.
    since: Mutex<Option<u64>>,
}

impl KeptImages {
    pub(crate) const fn within(bounds: Bounds) -> Self {
        Self { bounds, since: Mutex::new(None) }
    }

    /// Keeps `bytes` in `file`, somewhere under `folder`, and lets the oldest go when there is too much; whether they
    /// were kept. It writes, and may look the folder over: never on a thread that answers requests.
    pub(crate) fn keep(&self, folder: &Path, file: &Path, bytes: &[u8]) -> bool {
        if let Err(error) = whole::write(file, bytes) {
            tracing::warn!(path = %file.display(), %error, "cannot keep an image");
            return false;
        }
        let mut since = self.since.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = u64::try_from(bytes.len()).unwrap_or(u64::MAX).max(BLOCK);
        *since = match *since {
            Some(before) if before.saturating_add(kept) < self.bounds.every => Some(before + kept),
            _ => {
                self.look_over(folder);
                Some(0)
            }
        };
        true
    }

    /// Removes the oldest files under `folder` until what is left is within the bounds.
    fn look_over(&self, folder: &Path) {
        let mut files = list(folder);
        files.sort_unstable_by(|a, b| b.cmp(a));
        let (mut held, mut room) = (0, self.bounds.bytes);
        for (_, len, file) in files {
            match room.checked_sub(len.max(BLOCK)).filter(|_| held < self.bounds.files) {
                Some(left) => (held, room) = (held + 1, left),
                // One already gone, or not to be removed, is found again by the next look.
                None => drop(std::fs::remove_file(file)),
            }
        }
    }
}

/// Every file under `folder`, a project's folder and a revision's down, each with when it was written and how long it is.
fn list(folder: &Path) -> Vec<(SystemTime, u64, PathBuf)> {
    let (mut folders, mut files) = (vec![(folder.to_path_buf(), 0)], Vec::new());
    while let Some((folder, depth)) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            // Of the entry itself: a link is a file like any other, and is never followed.
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_dir() {
                files.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len(), entry.path()));
            } else if depth < 2 {
                folders.push((entry.path(), depth + 1));
            }
        }
    }
    files
}

/// The image kept in `file`, if one is, in the format its first bytes say, to be sent as it is read.
pub(crate) async fn kept(file: &Path) -> Option<(ImageFormat, FileBody)> {
    let file = file.to_owned();
    let opened = tokio::task::spawn_blocking(move || {
        let file = File::open(file).ok()?;
        let (mut first, len) = ([0; 12], file.metadata().ok()?.len());
        file.read_exact_at(&mut first, 0).ok()?;
        Some((ImageFormat::sniff(&first)?, FileBody::new(file, len)))
    });
    opened.await.ok().flatten()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use weft_testkit::TempDir;

    use super::*;

    /// Keeps `len` bytes as `name`, written `at` seconds in.
    fn keep(images: &KeptImages, folder: &Path, name: &str, len: usize, at: u64) {
        let file = folder.join(name);
        assert!(images.keep(folder, &file, &vec![1; len]));
        if let Ok(kept) = File::options().write(true).open(&file) {
            kept.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(at)).unwrap();
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = list(folder)
            .iter()
            .map(|(_, _, file)| file.strip_prefix(folder).unwrap().display().to_string())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn lets_the_oldest_images_of_every_app_go_past_what_may_be_kept() {
        let dir = TempDir::new("kept-images");
        // Every image is looked over as it is kept: 10,000 bytes, and what each takes is counted.
        let images = KeptImages::within(Bounds { files: 100, bytes: 20_000, every: 0 });
        keep(&images, dir.path(), "prj_1/rev_1/a.webp", 9_000, 1);
        keep(&images, dir.path(), "prj_2/rev_7/b.webp", 9_000, 2);
        assert_eq!(names(dir.path()), ["prj_1/rev_1/a.webp", "prj_2/rev_7/b.webp"], "within it, all stay");
        keep(&images, dir.path(), "prj_1/rev_2/remote-c.src", 9_000, 3);
        assert_eq!(names(dir.path()), ["prj_1/rev_2/remote-c.src", "prj_2/rev_7/b.webp"]);
        // An image larger than all that may be kept is not.
        keep(&images, dir.path(), "prj_1/rev_2/d.webp", 21_000, 4);
        assert_eq!(names(dir.path()), ["prj_1/rev_2/remote-c.src", "prj_2/rev_7/b.webp"]);
    }

    #[test]
    fn holds_no_more_files_than_it_may_however_short() {
        let dir = TempDir::new("kept-images-many");
        let images = KeptImages::within(Bounds { files: 3, bytes: u64::MAX, every: 0 });
        for at in 0..8 {
            keep(&images, dir.path(), &format!("prj_1/rev_1/{at}.png"), 1, at);
        }
        assert_eq!(names(dir.path()), ["prj_1/rev_1/5.png", "prj_1/rev_1/6.png", "prj_1/rev_1/7.png"]);
    }

    #[test]
    fn counts_what_was_kept_before_it_started_and_looks_again_only_once_enough_more_was() {
        let dir = TempDir::new("kept-images-restart");
        let earlier = KeptImages::within(Bounds { files: 100, bytes: u64::MAX, every: u64::MAX });
        for at in 0..5 {
            keep(&earlier, dir.path(), &format!("prj_1/rev_1/{at}.png"), 1, at);
        }
        let images = KeptImages::within(Bounds { files: 2, bytes: u64::MAX, every: 3 * BLOCK });
        keep(&images, dir.path(), "prj_1/rev_1/5.png", 1, 5);
        assert_eq!(names(dir.path()).len(), 2, "the first image it keeps has it look over all there are");
        keep(&images, dir.path(), "prj_1/rev_1/6.png", 1, 6);
        keep(&images, dir.path(), "prj_1/rev_1/7.png", 1, 7);
        assert_eq!(names(dir.path()).len(), 4, "not each time");
        keep(&images, dir.path(), "prj_1/rev_1/8.png", 1, 8);
        assert_eq!(names(dir.path()), ["prj_1/rev_1/7.png", "prj_1/rev_1/8.png"]);
    }
}
