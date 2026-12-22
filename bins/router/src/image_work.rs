//! The one way to the image optimiser, held to what a server can spare (decision 0022): a visitor picks the image, the
//! width and the quality, so whoever asks for many at once would otherwise have as many decoded at once, each up to
//! hundreds of megabytes and a processor to itself. A turn is taken before an image is so much as read, and is held on
//! the thread that makes it until it is made and kept, whether or not its visitor is still there.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use weft_domain::ImageFormat;
use weft_ports::{ImageError, ImageOptimizer};

use crate::kept_images::{BOUNDS, KeptImages};

/// The most images made at once on any server: half its processors otherwise, so its apps keep the rest.
const MOST_AT_ONCE: usize = 4;

/// The most originals fetched at once: each is held in memory until it is kept.
const MOST_FETCHES: usize = 8;

/// How long a visitor waits for their image's turn.
const WAIT: Duration = Duration::from_secs(10);

/// Leave to make one image.
pub(crate) type Turn = OwnedSemaphorePermit;

/// What an image is made into.
#[derive(Debug, Clone, Copy)]
pub(crate) struct To {
    pub(crate) width: u32,
    pub(crate) quality: u8,
    pub(crate) format: ImageFormat,
}

/// Where an image is kept: a file, under the folder every kept image is in.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    pub(crate) folder: PathBuf,
    pub(crate) file: PathBuf,
}

pub(crate) struct ImageWork {
    optimizer: Arc<dyn ImageOptimizer>,
    making: Arc<Semaphore>,
    fetching: Semaphore,
    kept: Arc<KeptImages>,
    pub(crate) wait: Duration,
}

impl ImageWork {
    pub(crate) fn over(optimizer: impl ImageOptimizer + 'static) -> Self {
        let processors = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Self::at_once(optimizer, (processors / 2).clamp(1, MOST_AT_ONCE))
    }

    pub(crate) fn at_once(optimizer: impl ImageOptimizer + 'static, most: usize) -> Self {
        Self {
            optimizer: Arc::new(optimizer),
            making: Arc::new(Semaphore::new(most)),
            fetching: Semaphore::new(MOST_FETCHES),
            kept: Arc::new(KeptImages::within(BOUNDS)),
            wait: WAIT,
        }
    }

    /// A turn to make an image, once one is free; `None` when that takes too long.
    pub(crate) async fn turn(&self) -> Option<Turn> {
        tokio::time::timeout(self.wait, Arc::clone(&self.making).acquire_owned()).await.ok()?.ok()
    }

    /// What `fetch` answers, once fewer originals than may be are being fetched; `None` when that takes too long.
    pub(crate) async fn fetching<T>(&self, fetch: impl Future<Output = T>) -> Option<T> {
        let turn = tokio::time::timeout(self.wait, self.fetching.acquire()).await.ok()?.ok()?;
        let fetched = fetch.await;
        drop(turn);
        Some(fetched)
    }

    /// `source` made into `to` in `turn` and kept in `place`: its bytes back only when they could not be kept.
    pub(crate) async fn make(
        &self,
        turn: Turn,
        source: Vec<u8>,
        to: To,
        place: Place,
    ) -> Result<Option<Vec<u8>>, ImageError> {
        let (optimizer, kept) = (Arc::clone(&self.optimizer), Arc::clone(&self.kept));
        let made = tokio::task::spawn_blocking(move || {
            let made = optimizer.optimize(&source, to.width, to.quality, to.format)?;
            let was_kept = kept.keep(&place.folder, &place.file, &made);
            drop(turn);
            Ok((!was_kept).then_some(made))
        });
        made.await.unwrap_or_else(|_| Err(ImageError::Failed("the optimiser stopped".to_owned())))
    }

    /// Keeps `bytes`, an original, in `place`: its bytes back only when they could not be kept.
    pub(crate) async fn keep(&self, bytes: Vec<u8>, place: Place) -> Option<Vec<u8>> {
        let kept = Arc::clone(&self.kept);
        let keep = move || (!kept.keep(&place.folder, &place.file, &bytes)).then_some(bytes);
        tokio::task::spawn_blocking(keep).await.ok().flatten()
    }
}
