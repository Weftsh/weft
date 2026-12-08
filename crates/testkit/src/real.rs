//! What a contract run against a real vendor needs (decision 0125): its settings, and names no other run has.

use std::io::Read;

/// A setting the run needs: set and not empty, or the run fails naming it.
pub fn setting(name: &str) -> String {
    let set = std::env::var(name).ok().filter(|value| !value.is_empty());
    set.unwrap_or_else(|| panic!("{name}: see the doc comment of the test module that reads it"))
}

/// `bytes` bytes of the system's randomness, in lowercase hex.
pub fn random_hex(bytes: usize) -> String {
    let mut random = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom").and_then(|mut source| source.read_exact(&mut random)).unwrap();
    random.iter().map(|byte| format!("{byte:02x}")).collect()
}
