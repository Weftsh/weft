//! What an image says about how it runs (decision 0077): its entrypoint and command, its variables, its working
//! directory and the ports it exposes. Built from a Dockerfile, kept beside the image's filesystem, and read
//! again when the app starts.

use serde::{Deserialize, Serialize};

/// An image's run configuration, as Docker keeps it in the image.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageConfig {
    #[serde(default)]
    pub entrypoint: Vec<String>,
    #[serde(default)]
    pub cmd: Vec<String>,
    /// The image's own variables, in its order: the project's come after them, and win.
    #[serde(default)]
    // In the image, for whoever has it.
    // ast-grep-ignore: secret-by-another-name-in-derived-debug
    pub env: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    /// The TCP ports the image exposes, lowest first.
    #[serde(default)]
    pub exposed_ports: Vec<u16>,
}

impl ImageConfig {
    /// The port an image app listens on inside when its image exposes none, as many images built for platforms
    /// that set `PORT` assume.
    pub const DEFAULT_PORT: u16 = 8080;

    /// Where in a revision's checkout its image's filesystem is put, and runs from.
    pub const ROOTFS: &'static str = ".weft-image/rootfs";

    /// The `PATH` its programs are found on when the image names none, as Docker gives every container.
    pub const PATH: &'static str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

    /// The program and its arguments: the entrypoint, then the command, as Docker runs them. Empty when the image
    /// names neither, and then there is nothing to run.
    pub fn args(&self) -> Vec<String> {
        self.entrypoint.iter().chain(&self.cmd).cloned().collect()
    }

    /// The program and its arguments as one command line, each word quoted as `sh` needs it: the app's web
    /// process as the deploy names it, and how it runs as a plain process where there are no containers.
    pub fn command(&self) -> String {
        self.args().iter().map(|word| quoted(word)).collect::<Vec<_>>().join(" ")
    }

    /// The port the app listens on inside its network: the lowest TCP port the image exposes, else 8080.
    pub fn port(&self) -> u16 {
        self.exposed_ports.iter().copied().min().unwrap_or(Self::DEFAULT_PORT)
    }

    /// The directory the app starts in: `/` when the image names none.
    pub fn working_dir(&self) -> &str {
        self.working_dir.as_deref().filter(|dir| !dir.is_empty()).unwrap_or("/")
    }

    /// The image's variables from Docker's `KEY=value` lines; a line with no `=` is a variable set to nothing.
    pub fn env_from_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<(String, String)> {
        lines
            .into_iter()
            .map(|line| line.split_once('=').unwrap_or((line, "")))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect()
    }

    /// The TCP ports among Docker's exposed-port keys (`3000/tcp`, or `3000`, which is TCP), lowest first; UDP and
    /// anything that is not a port are left out.
    pub fn tcp_ports<'a>(keys: impl IntoIterator<Item = &'a str>) -> Vec<u16> {
        let mut ports: Vec<u16> = keys
            .into_iter()
            .filter_map(|key| match key.split_once('/') {
                Some((port, protocol)) if protocol.eq_ignore_ascii_case("tcp") => port.parse().ok(),
                Some(_) => None,
                None => key.parse().ok(),
            })
            .filter(|port| *port != 0)
            .collect();
        ports.sort_unstable();
        ports.dedup();
        ports
    }
}

/// `word` as `sh` reads it back: as it is when it holds nothing the shell would read, else in single quotes.
fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-./:=@%+,".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_its_command_as_a_shell_reads_it_back() {
        let config = ImageConfig {
            entrypoint: vec!["/bin/sh".into(), "-c".into()],
            cmd: vec!["exec node server.js --name \"it's\" $HOME".into(), String::new()],
            ..ImageConfig::default()
        };
        assert_eq!(config.command(), r#"/bin/sh -c 'exec node server.js --name "it'\''s" $HOME' ''"#);
        let plain =
            ImageConfig { cmd: vec!["node".into(), "dist/server.js".into()], ..ImageConfig::default() };
        assert_eq!(plain.command(), "node dist/server.js");
    }

    #[test]
    fn runs_the_entrypoint_with_the_command_after_it() {
        let config = ImageConfig {
            entrypoint: vec!["docker-entrypoint.sh".into()],
            cmd: vec!["node".into(), "server.js".into()],
            ..ImageConfig::default()
        };
        assert_eq!(config.args(), ["docker-entrypoint.sh", "node", "server.js"]);
        assert!(ImageConfig::default().args().is_empty());
    }

    #[test]
    fn listens_on_the_lowest_tcp_port_it_exposes_else_8080() {
        let ports = ImageConfig::tcp_ports(["8443/tcp", "53/udp", "3000/tcp", "x/tcp", "9000", "3000"]);
        assert_eq!(ports, [3000, 8443, 9000]);
        assert_eq!(ImageConfig { exposed_ports: ports, ..ImageConfig::default() }.port(), 3000);
        assert_eq!(ImageConfig::default().port(), 8080);
        assert_eq!(ImageConfig::tcp_ports(["0/tcp", "53/udp"]), Vec::<u16>::new());
    }

    #[test]
    fn starts_in_the_root_when_the_image_names_no_directory() {
        assert_eq!(ImageConfig::default().working_dir(), "/");
        let config = ImageConfig { working_dir: Some("/app".into()), ..ImageConfig::default() };
        assert_eq!(config.working_dir(), "/app");
    }

    #[test]
    fn reads_dockers_variable_lines() {
        let env = ImageConfig::env_from_lines(["PATH=/usr/bin:/bin", "EMPTY", "A=b=c"]);
        let expected = [("PATH", "/usr/bin:/bin"), ("EMPTY", ""), ("A", "b=c")];
        assert_eq!(env, expected.map(|(k, v)| (k.to_owned(), v.to_owned())));
    }

    #[test]
    fn keeps_its_file_as_written() {
        let config = ImageConfig {
            cmd: vec!["node".into()],
            env: vec![("NODE_ENV".into(), "production".into())],
            working_dir: Some("/app".into()),
            exposed_ports: vec![3000],
            ..ImageConfig::default()
        };
        let text = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<ImageConfig>(&text).unwrap(), config);
        assert_eq!(serde_json::from_str::<ImageConfig>("{}").unwrap(), ImageConfig::default());
    }
}
