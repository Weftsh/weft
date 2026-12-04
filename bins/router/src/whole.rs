//! Files read by other requests or processes, written whole or not at all: beside where they go, under a name no
//! other write uses, then renamed into place. Two writes sharing one temporary name renamed each other's, or one
//! half-written, which a cache would then hand out for as long as it kept it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes `bytes` to `path`, making its folder if need be: a reader finds the file as it was or as it is now, never
/// part of it.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    let temp = path.with_file_name(format!(".{name}.{}.{n}.tmp", std::process::id()));
    let written = std::fs::write(&temp, bytes).and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        // What could not be put in place is not left beside it.
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// [`write`], off the threads that answer requests; whether the file was kept.
pub(crate) async fn keep(path: PathBuf, bytes: &[u8]) -> bool {
    let bytes = bytes.to_vec();
    matches!(tokio::task::spawn_blocking(move || write(&path, &bytes)).await, Ok(Ok(())))
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;

    use super::write;

    /// Two first requests for one image both make it and keep it at once.
    #[test]
    fn writes_at_once_to_one_file_each_leave_it_whole() {
        let dir = weft_testkit::TempDir::new("whole");
        let path = dir.path().join("image-cache/prj_1/rev_1/w640-q75.webp");
        let size = 256 * 1024;
        let start = Barrier::new(8);
        let failures: Vec<String> = std::thread::scope(|scope| {
            let writers: Vec<_> = (0..8u8)
                .map(|n| {
                    let (path, start) = (&path, &start);
                    scope.spawn(move || {
                        let bytes = vec![b'a' + n; size];
                        start.wait();
                        (0..100)
                            .filter_map(|_| {
                                if let Err(error) = write(path, &bytes) {
                                    return Some(error.to_string());
                                }
                                let read = std::fs::read(path).unwrap_or_default();
                                let whole = read.len() == size && read.iter().all(|byte| *byte == read[0]);
                                (!whole).then(|| format!("read {} bytes, not one write's {size}", read.len()))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            writers.into_iter().flat_map(|writer| writer.join().unwrap()).collect()
        });
        assert_eq!(failures, Vec::<String>::new(), "every write left the file whole");
    }
}
