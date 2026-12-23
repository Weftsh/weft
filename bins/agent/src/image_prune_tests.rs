//! Pruning the image builder's store from the agent (decision 0192): under the disk floor before any build kept
//! here goes, periodically while idle, and never failing where the builder cannot prune.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use weft_adapter_fakes::MemoryRuntime;
use weft_domain::ImageConfig;
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};
use weft_testkit::TempDir;

use super::*;

/// An image builder that counts how often its store is pruned, and frees `frees` bytes of the disk each time; and has
/// `kept` images more that it gives up, as many bytes each.
#[derive(Clone, Default)]
struct Counting {
    pruned: Arc<AtomicUsize>,
    kept: Arc<AtomicUsize>,
    frees: u64,
    free: Option<Arc<AtomicU64>>,
}

impl ImageBuilder for Counting {
    fn build(&self, _build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        Err(ImageBuildError::Unavailable("not built here".to_owned()))
    }

    fn prune_unused(&self) {
        self.pruned.fetch_add(1, Ordering::SeqCst);
        if let Some(free) = &self.free {
            free.fetch_add(self.frees, Ordering::SeqCst);
        }
    }

    fn make_room(&self, enough: &dyn Fn() -> bool) -> bool {
        let mut gave_up = false;
        while !enough() && self.kept.load(Ordering::SeqCst) > 0 {
            self.kept.fetch_sub(1, Ordering::SeqCst);
            if let Some(free) = &self.free {
                free.fetch_add(self.frees, Ordering::SeqCst);
            }
            gave_up = true;
        }
        gave_up
    }
}

#[test]
fn under_the_floor_the_image_store_is_pruned_before_any_build_kept_here_is_removed() {
    let data = TempDir::new("agent-image-prune-floor");
    let runtime = Arc::new(MemoryRuntime::default());
    let free = Arc::new(AtomicU64::new(3 * MIB));
    let images = Counting { frees: 20 * MIB, free: Some(Arc::clone(&free)), ..Counting::default() };
    let agent = two_apps_on(&data, &runtime, Arc::clone(&free)).with_images(images.clone());
    // An old build nothing routes, which would go if pruning the store were not enough.
    build(data.path(), "prj_1", "rev_0", 2 * HOUR);
    agent.look_at_disk();
    assert_eq!(images.pruned.load(Ordering::SeqCst), 1, "pruned under the floor");
    assert!(kept(data.path(), "prj_1", "rev_0"), "the store freed enough, so the old build stayed");
    assert_eq!(agent.apps.running_apps().unwrap().len(), 2, "and no app was stopped");
}

#[test]
fn under_the_floor_images_kept_for_a_build_to_come_go_only_while_the_disk_is_short_and_before_any_build() {
    let data = TempDir::new("agent-image-room");
    let runtime = Arc::new(MemoryRuntime::default());
    let free = Arc::new(AtomicU64::new(3 * MIB));
    let kept = Arc::new(AtomicUsize::new(3));
    let images = Counting {
        frees: 4 * MIB,
        free: Some(Arc::clone(&free)),
        kept: Arc::clone(&kept),
        ..Counting::default()
    };
    let agent = two_apps_on(&data, &runtime, Arc::clone(&free)).with_images(images);
    build(data.path(), "prj_1", "rev_0", 2 * HOUR);
    agent.look_at_disk();
    assert_eq!(kept.load(Ordering::SeqCst), 2, "one was enough, with what the prune freed");
    assert!(super::kept(data.path(), "prj_1", "rev_0"), "so the old build stayed");
}

#[test]
fn above_the_floor_a_look_at_the_disk_prunes_nothing() {
    let data = TempDir::new("agent-image-prune-clear");
    let runtime = Arc::new(MemoryRuntime::default());
    let images = Counting::default();
    let agent = two_apps(&data, &runtime, 50).with_images(images.clone());
    agent.look_at_disk();
    assert_eq!(images.pruned.load(Ordering::SeqCst), 0);
}

#[test]
fn the_store_is_pruned_once_an_hour_while_idle_and_not_on_every_look() {
    let data = TempDir::new("agent-image-prune-idle");
    let runtime = Arc::new(MemoryRuntime::default());
    let images = Counting::default();
    let agent = two_apps(&data, &runtime, 50).with_images(images.clone());
    agent.prune_images_if_due();
    agent.prune_images_if_due();
    agent.prune_images_if_due();
    assert_eq!(images.pruned.load(Ordering::SeqCst), 1);
}

#[test]
fn a_server_that_builds_no_images_prunes_nothing_and_keeps_its_floor() {
    let data = TempDir::new("agent-image-prune-none");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = two_apps(&data, &runtime, 3);
    assert!(!agent.prune_images());
    agent.prune_images_if_due();
    agent.look_at_disk();
    assert_eq!(agent.apps.running_apps().unwrap().len(), 2);
}
