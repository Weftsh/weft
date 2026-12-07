use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

fn modes(path: &std::path::Path) {
    // ruleid: world-writable-mode
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o777)).ok();
    // ruleid: world-writable-mode
    std::fs::OpenOptions::new().create(true).write(true).mode(0o666).open(path).ok();
    // ok: world-writable-mode
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).ok();
    // ok: world-writable-mode
    std::fs::OpenOptions::new().create(true).write(true).mode(0o600).open(path).ok();
}
