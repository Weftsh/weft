//! A runtime that runs nothing: it remembers what it was asked to start, and tests make processes exit.

use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::AppLimits;
use weft_ports::{ProcessSpec, ProcessStatus, Runtime, RuntimeError};

use crate::lock;

#[derive(Debug, Default)]
pub struct MemoryRuntime {
    processes: Mutex<BTreeMap<String, (ProcessSpec, ProcessStatus)>>,
    output: Mutex<BTreeMap<String, String>>,
}

impl MemoryRuntime {
    /// Makes a process stop by itself, as a crash would.
    pub fn exit(&self, id: &str, code: Option<i32>, output_tail: &str) {
        if let Some((_, status)) = lock(&self.processes).get_mut(id) {
            *status = ProcessStatus::Exited { code, output_tail: output_tail.to_owned() };
            lock(&self.output).insert(id.to_owned(), output_tail.to_owned());
        }
    }

    /// Makes a running process print something.
    pub fn print(&self, id: &str, text: &str) {
        lock(&self.output).entry(id.to_owned()).or_default().push_str(text);
    }

    /// How a process was started, while the runtime knows it.
    pub fn spec(&self, id: &str) -> Option<ProcessSpec> {
        lock(&self.processes).get(id).map(|(spec, _)| spec.clone())
    }
}

impl Runtime for MemoryRuntime {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        let mut processes = lock(&self.processes);
        if !matches!(processes.get(&spec.id), Some((_, ProcessStatus::Running))) {
            processes.insert(spec.id.clone(), (spec.clone(), ProcessStatus::Running));
        }
        Ok(())
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        if let Some((spec, ProcessStatus::Running)) = lock(&self.processes).get_mut(id) {
            spec.limits = limits;
        }
        Ok(())
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        lock(&self.processes).remove(id);
        lock(&self.output).remove(id);
        Ok(())
    }

    fn processes(&self) -> Vec<(String, ProcessStatus)> {
        lock(&self.processes).iter().map(|(id, (_, status))| (id.clone(), status.clone())).collect()
    }

    fn output_tail(&self, id: &str) -> String {
        lock(&self.output).get(id).cloned().unwrap_or_default()
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        let output = self.output_tail(id);
        let end = output.len() as u64;
        let start = if from > end { 0 } else { from };
        let text = output.get(usize::try_from(start).unwrap_or(0)..).unwrap_or_default().to_owned();
        (text, end)
    }

    /// Its processes are only records, kept as they are.
    fn hand_over(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::runtime_contract!((MemoryRuntime::default(), ()));

    #[test]
    fn replaces_a_process_that_exited() {
        let runtime = MemoryRuntime::default();
        let dir = weft_testkit::TempDir::new("memory-runtime");
        let spec = weft_testkit::runtime::long_running("prj_1.rev_1.web", &dir);
        runtime.start(&spec).unwrap();
        runtime.exit("prj_1.rev_1.web", Some(1), "boom");
        assert!(matches!(&runtime.processes()[..], [(_, ProcessStatus::Exited { code: Some(1), .. })]));
        runtime.start(&spec).unwrap();
        assert_eq!(runtime.processes(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    }
}
