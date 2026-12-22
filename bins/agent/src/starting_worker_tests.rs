//! Image workers (decision 0206): start without publishing a port, fail if they exit on startup.

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryRuntime};
use weft_domain::{ConfigKind, DeploySpec, ImageConfig, Service, ServiceKind};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::{Apps, WantedProcess};

fn worker(id: &str) -> WantedProcess {
    let service = Service {
        name: "worker".to_owned(),
        kind: ServiceKind::Worker,
        command: "node worker.js".to_owned(),
    };
    WantedProcess { id: id.to_owned(), project: "prj_1".to_owned(), revision: "rev_1".to_owned(), service }
}

fn image_worker_spec(data: &std::path::Path) {
    let mut spec = DeploySpec::empty(ConfigKind::Dockerfile);
    spec.services.push(Service {
        name: "worker".to_owned(),
        command: "node worker.js".to_owned(),
        kind: ServiceKind::Worker,
    });
    spec.image = Some(ImageConfig::default());
    let build = data.join("builds/prj_1");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    std::fs::create_dir_all(build.join(ImageConfig::ROOTFS)).unwrap();
}

#[test]
fn starts_an_image_worker_without_publishing_a_port() {
    let data = TempDir::new("agent-starting-image-worker");
    image_worker_spec(data.path());
    let runtime = Arc::new(MemoryRuntime::default());
    let apps =
        Apps::new(data.path().to_path_buf(), Box::new(Arc::clone(&runtime)), Duration::from_secs(2), {
            Box::new(ManualClock::at(0))
        });
    assert!(apps.start(&worker("prj_1.rev_1.worker")).is_ok());
    assert!(apps.listening().is_empty(), "workers are not published to the router");
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]);
    let spec = runtime.spec("prj_1.rev_1.worker").expect("started");
    assert!(spec.image.is_some(), "image workers run from their rootfs");
    assert!(spec.env.iter().any(|(k, _)| k == "PORT"), "pasta still gets a loopback port: {:?}", spec.env);
}

#[test]
fn fails_an_image_worker_that_exits_on_startup() {
    let data = TempDir::new("agent-starting-image-worker-exit");
    image_worker_spec(data.path());
    let runtime = Arc::new(MemoryRuntime::default());
    runtime.die_on_start(1, "boom");
    let apps =
        Apps::new(data.path().to_path_buf(), Box::new(Arc::clone(&runtime)), Duration::from_secs(2), {
            Box::new(ManualClock::at(0))
        });
    let err = apps.start(&worker("prj_1.rev_1.worker")).unwrap_err();
    assert!(err.contains("exited"), "{err}");
    assert!(err.contains("boom") || err.contains("startup"), "{err}");
    assert!(apps.listening().is_empty());
}
