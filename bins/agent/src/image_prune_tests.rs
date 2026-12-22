//! Pruning the image builder's store from the agent (decision 0192): under the disk floor before any build kept
//! here goes, periodically while idle, and never failing where the builder cannot prune.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use weft_adapter_fakes::MemoryRuntime;
use weft_domain::ImageConfig;
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};
use weft_testkit::TempDir;

use super::*;

/// An image builder that counts how often its store is pruned, and frees `frees` bytes of the disk each time. It keeps
/// `stores` stores for its next builds, each `a_store` bytes of the disk.
#[derive(Clone, Default)]
struct Counting {
    pruned: Arc<AtomicUsize>,
    frees: u64,
    free: Option<Arc<AtomicU64>>,
    stores: Arc<AtomicU64>,
    a_store: u64,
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
        let kept = self.stores.load(Ordering::SeqCst);
        while !enough() && self.stores.load(Ordering::SeqCst) > 0 {
            self.stores.fetch_sub(1, Ordering::SeqCst);
            if let Some(free) = &self.free {
                free.fetch_add(self.a_store, Ordering::SeqCst);
            }
        }
        self.stores.load(Ordering::SeqCst) < kept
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

/// It keeps three, on the disk `free` says.
fn three_stores(free: &Arc<AtomicU64>, a_store: u64) -> Counting {
    let stores = Arc::new(AtomicU64::new(3));
    Counting { free: Some(Arc::clone(free)), stores, a_store, ..Counting::default() }
}

#[test]
fn what_the_next_images_start_from_goes_until_there_is_room_before_an_app_is_stopped() {
    let data = TempDir::new("agent-image-room");
    let runtime = Arc::new(MemoryRuntime::default());
    let free = Arc::new(AtomicU64::new(15 * MIB));
    let images = three_stores(&free, 3 * MIB);
    let agent = two_apps_on(&data, &runtime, Arc::clone(&free)).with_images(images.clone());
    build(data.path(), "prj_1", "rev_0", 2 * HOUR);
    agent.look_at_disk();
    writes(&data, "prj_2/rev_2", 1_000);
    free.store(6 * MIB, Ordering::SeqCst);
    agent.look_at_disk();
    assert!(!kept(data.path(), "prj_1", "rev_0"), "an old build goes before them");
    assert_eq!(images.stores.load(Ordering::SeqCst), 1, "no more than there is room for");
    assert_eq!(agent.apps.running_apps().unwrap().len(), 2, "and no app was stopped");
}

#[test]
fn an_app_that_fills_the_disk_is_stopped_all_the_same_once_the_image_builder_has_nothing_left_to_give() {
    let data = TempDir::new("agent-image-no-room");
    let runtime = Arc::new(MemoryRuntime::default());
    let free = Arc::new(AtomicU64::new(15 * MIB));
    let images = three_stores(&free, 0);
    let agent = two_apps_on(&data, &runtime, Arc::clone(&free)).with_images(images.clone());
    agent.look_at_disk();
    writes(&data, "prj_2/rev_2", 1_000);
    free.store(6 * MIB, Ordering::SeqCst);
    agent.look_at_disk();
    assert_eq!(images.stores.load(Ordering::SeqCst), 0);
    assert_eq!(agent.apps.running_apps().unwrap().into_iter().collect::<Vec<_>>(), ["prj_1/rev_1"]);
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
