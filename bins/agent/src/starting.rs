//! Starting an app's process, or bringing it back from its snapshot, and waiting for a web process to listen
//! on its `PORT` before the router is told where it is.

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use weft_adapter_crypto::IdentityKey;
use weft_application::WantedProcess;
use weft_contracts::{IDENTITY_KEY_FILE, IDENTITY_KEY_VARIABLE, Upstreams};
use weft_ports::{ProcessSpec, ProcessStatus};

use super::Apps;

impl Apps {
    /// Starts a process from its build, a web process on a port of its own, and waits for it to listen.
    pub(super) fn start(&self, process: &WantedProcess) -> Result<(), String> {
        let port = if process.is_web() {
            // Never a port a frozen app will wake on.
            let mut taken: BTreeSet<u16> = self.listening().values().map(|(_, port)| *port).collect();
            taken.extend(self.snapshots.ports());
            Some(crate::app_ports::pick(&taken)?)
        } else {
            None
        };
        let spec = self.process_spec(process, port)?;
        self.runtime.start(&spec).map_err(|e| e.to_string())?;
        // A started process begins a new output.
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).remove(&process.id);
        port.map_or(Ok(()), |port| self.serving(process, port))
    }

    /// Brings a process back from its snapshot, on the port it had, held to its limits as they are now. Its
    /// output goes on where it was.
    pub(super) fn restore(&self, process: &WantedProcess, port: Option<u16>) -> Result<(), String> {
        let spec = self.process_spec(process, port)?;
        let image = self.snapshots.image(&process.id);
        self.runtime.restore(&spec, &image).map_err(|e| e.to_string())?;
        port.map_or(Ok(()), |port| self.serving(process, port))
    }

    /// How a process runs: its command in its build, with its revision's variables, its `PORT`, and the server's
    /// public identity key, which checks who the router says opened the app (decision 0059).
    fn process_spec(&self, process: &WantedProcess, port: Option<u16>) -> Result<ProcessSpec, String> {
        let mut env = self.env(&process.project, &process.revision);
        if let Some(port) = port {
            env.insert("PORT".to_owned(), port.to_string());
        }
        match IdentityKey::kept_at(&self.data_dir.join(IDENTITY_KEY_FILE)) {
            Ok(key) => {
                env.insert(IDENTITY_KEY_VARIABLE.to_owned(), key.jwk());
            }
            Err(error) => eprintln!("{} starts without {IDENTITY_KEY_VARIABLE}: {error}", process.id),
        }
        let checkout = self.data_dir.join("builds").join(&process.project).join(&process.revision);
        let root = self.spec(&process.project, &process.revision).map(|spec| spec.root()).transpose();
        let root = root.map_err(|e| format!("not starting {}: {e}", process.id))?.flatten();
        Ok(ProcessSpec {
            id: process.id.clone(),
            command: process.service.command.clone(),
            dir: root.map_or_else(|| checkout.clone(), |root| checkout.join(root.as_str())),
            build: checkout,
            env: env.into_iter().collect(),
            limits: self.held.limits(&Upstreams::key(&process.project, &process.revision)),
        })
    }

    /// Waits for a web process to listen on its port, then publishes it; stops it if it does not.
    fn serving(&self, process: &WantedProcess, port: u16) -> Result<(), String> {
        if let Err(reason) = self.wait_until_listening(&process.id, port) {
            self.stop(&process.id);
            return Err(reason);
        }
        let key = Upstreams::key(&process.project, &process.revision);
        self.listening().insert(process.id.clone(), (key, port));
        self.remember();
        Ok(())
    }

    /// Waits for a web process to accept connections on its port; fails, with its output, if it exits
    /// first or takes longer than the start timeout.
    fn wait_until_listening(&self, id: &str, port: u16) -> Result<(), String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let started = Instant::now();
        loop {
            if TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok() {
                return Ok(());
            }
            let exited = self.runtime.processes().into_iter().find_map(|(found, status)| match status {
                ProcessStatus::Exited { code, output_tail } if found == id => Some((code, output_tail)),
                _ => None,
            });
            if let Some((code, output)) = exited {
                let code = code.map_or_else(String::new, |code| format!(" with code {code}"));
                return Err(format!("the web process exited{code} before listening on its PORT:\n{output}"));
            }
            if started.elapsed() >= self.start_timeout {
                let output = self.runtime.output_tail(id);
                return Err(format!(
                    "the web process did not listen on its PORT ({port}) within {}s:\n{output}",
                    self.start_timeout.as_secs()
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
