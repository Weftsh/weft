use std::fs;
use std::process::Command;
use std::time::Duration;

async fn reads_a_file_on_a_worker(path: &str) -> Vec<u8> {
    // ruleid: blocking-call-in-async
    std::fs::read(path).unwrap_or_default()
}

async fn reads_through_an_import(path: &str) -> Vec<u8> {
    // ruleid: blocking-call-in-async
    fs::read(path).unwrap_or_default()
}

async fn sleeps_a_worker() {
    // ruleid: blocking-call-in-async
    std::thread::sleep(Duration::from_millis(10));
}

async fn waits_for_a_program() -> bool {
    // ruleid: blocking-call-in-async
    Command::new("true").status().is_ok()
}

impl Store {
    async fn get(&self) -> Vec<u8> {
        // ruleid: blocking-call-in-async
        std::fs::read("kept").unwrap_or_default()
    }
}

async fn reads_a_file_on_the_blocking_pool(path: String) -> Vec<u8> {
    // ok: blocking-call-in-async
    tokio::task::spawn_blocking(move || std::fs::read(path).unwrap_or_default()).await.unwrap_or_default()
}

async fn sleeps_without_blocking() {
    // ok: blocking-call-in-async
    tokio::time::sleep(Duration::from_millis(10)).await;
}

fn reads_a_file_off_the_runtime(path: &str) -> Vec<u8> {
    // ok: blocking-call-in-async
    std::fs::read(path).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_test_may_block() {
        // ok: blocking-call-in-async
        std::fs::read("kept").unwrap();
    }
}
