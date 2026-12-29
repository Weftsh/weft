use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use weft_domain::AppLimits;
use weft_ports::CommandSpec;

use crate::config::Common;
use crate::host::Host;

fn host() -> Host {
    Host {
        root: true,
        uid: 0,
        gid: 0,
        delegated: Err("not handed one".to_owned()),
        swap: true,
        layout: Vec::new(),
        etc: Vec::new(),
        open_files: None,
        tools: Vec::new(),
    }
}

/// A system's build, as an agent whose settings name a proxy's certificates under `/root` makes it.
fn made(given: &[(String, String)]) -> Value {
    let host = host();
    let passed = [
        ("LANG".to_owned(), "C.UTF-8".to_owned()),
        ("SSL_CERT_FILE".to_owned(), "/root/.proxy/ca.pem".to_owned()),
        ("NODE_EXTRA_CA_CERTS".to_owned(), "/root/.proxy/ca.pem".to_owned()),
        ("HTTPS_PROXY".to_owned(), "http://127.0.0.1:3128".to_owned()),
    ];
    let certificates = [PathBuf::from("/root/.proxy/ca.pem")];
    let common = Common {
        host: &host,
        cgroup: None,
        limits: AppLimits::BUILD,
        user: (65534, 65534),
        passed: &passed,
        certificates: &certificates,
        toolchain: &[],
        gvisor: false,
        network: None,
        hosts: None,
    };
    let checkout = Path::new("/var/lib/weft/builds/prj_1/rev_1");
    let spec = CommandSpec {
        command: "jekyll build",
        dir: checkout,
        checkout,
        env: given,
        timeout: Duration::from_secs(30),
        output: None,
        wrapper: None,
        home: None,
        image_root: None,
        system_root: Some(Path::new("/var/lib/weft/systems/ruby/1/rootfs")),
        toolchain: &[],
        programs: &[],
        reach: &[],
        services: None,
    };
    let system = Path::new("/var/lib/weft/systems/ruby/1/rootfs");
    super::system(&common, &spec, json!(["sh", "-c", "jekyll build"]), system, Path::new("/tmp/scratch"))
}

fn env(config: &Value) -> Vec<String> {
    config["process"]["env"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect()
}

/// Ruby's image keeps `/root` to root alone, so a build there, which runs as nobody, could not reach a certificate file
/// at the path the agent's settings name; Bundler then refused rubygems.org through the server's proxy.
#[test]
fn shows_a_systems_build_the_certificates_at_a_path_of_its_own_and_points_their_variables_there() {
    let config = made(&[]);
    let mounts = config["mounts"].as_array().unwrap();
    let certificate =
        mounts.iter().find(|m| m["source"] == "/root/.proxy/ca.pem").expect("the certificate is shown");
    assert_eq!(certificate["destination"], "/weft/certificates/0.pem");
    let options: Vec<&str> =
        certificate["options"].as_array().unwrap().iter().map(|o| o.as_str().unwrap()).collect();
    assert!(options.contains(&"ro") && options.contains(&"noexec"), "{options:?}");
    assert!(
        !mounts.iter().any(|m| m["destination"] == "/root/.proxy/ca.pem"),
        "nothing at the server's path"
    );
    let env = env(&config);
    assert!(env.contains(&"SSL_CERT_FILE=/weft/certificates/0.pem".to_owned()), "{env:?}");
    assert!(env.contains(&"NODE_EXTRA_CA_CERTS=/weft/certificates/0.pem".to_owned()), "{env:?}");
    assert!(env.contains(&"HTTPS_PROXY=http://127.0.0.1:3128".to_owned()), "{env:?}");
    assert!(env.contains(&"NO_PROXY=.internal".to_owned()), "a service is not asked for by it: {env:?}");
}

#[test]
fn leaves_a_certificate_variable_the_project_sets_to_the_project() {
    let given = [("SSL_CERT_FILE".to_owned(), "/weft/build/certs/own.pem".to_owned())];
    let env = env(&made(&given));
    let named: Vec<&String> = env.iter().filter(|line| line.starts_with("SSL_CERT_FILE=")).collect();
    assert_eq!(named, ["SSL_CERT_FILE=/weft/build/certs/own.pem"]);
}
