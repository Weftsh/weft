use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;
use crate::{AgentHello, CallerPorts, RoutingTable};

fn read<T: DeserializeOwned>(said: Value) -> T {
    serde_json::from_value(said).unwrap()
}

/// A database with a restore in hand, each of its secrets a text of its own.
fn told() -> Value {
    json!({
        "services": [{
            "id": "svc_1", "name": "shop-db", "image": "postgres@sha256:0f", "command": ["sh", "/etc/weft/start.sh"],
            "variables": { "POSTGRES_PASSWORD": "made-up-password", "POSTGRES_INITDB_ARGS": "made-up-value" },
            "files": { "/etc/weft/start.sh": "made-up-file" },
            "data": "/var/lib/postgresql/data", "port": 5432, "check": { "by": "tcp", "port": 5432 },
            "limits": { "memory_mb": 512, "cpu_millis": 1000, "pids": 256 },
            "work": {
                "id": "wrk_1", "until": 9, "object": "shop-db/1.dump",
                "task": { "kind": "restore", "command": ["restore", "{path}"], "bytes": 7, "sha256": "0f" },
                "bucket": {
                    "endpoint": "https://s3.example.com", "region": "eu", "bucket": "acme", "prefix": "weft",
                    "access_key_id": "made-up-key-id", "secret_access_key": "made-up-key",
                },
            },
            "cannot_start": "its password no longer opens",
        }],
        "deleted": ["svc_2"],
    })
}

#[test]
fn what_a_server_is_to_run_is_read_as_it_was_said() {
    let services: AgentServices = read(told());
    assert_eq!(serde_json::to_value(&services).unwrap(), told());
}

/// Each type that holds a secret by itself too: a line may print any of them.
#[test]
fn debug_shows_no_password_no_variables_value_and_no_bucket_key() {
    let services: AgentServices = read(told());
    let service = services.services[0].clone();
    let work = service.work.clone().unwrap();
    for shown in [
        format!("{services:?}"),
        format!("{services:#?}"),
        format!("{service:?}"),
        format!("{work:?}"),
        format!("{:?}", work.bucket),
    ] {
        assert!(!shown.contains("made-up"), "{shown}");
    }
    let shown = format!("{service:?}");
    for told in ["shop-db", "POSTGRES_PASSWORD", "/etc/weft/start.sh", "wrk_1", "acme", "no longer opens"] {
        assert!(shown.contains(told), "{told} is no secret, and helps: {shown}");
    }
}

/// What a report says is what its server may print too: it has no field a secret belongs in.
#[test]
fn a_report_has_no_field_for_a_secret() {
    let report = json!({ "server": "srv_a", "services": [
        { "id": "svc_1", "state": { "is": "starting", "step": "fetching_image", "why": "the disk is 97% full" } },
        { "id": "svc_2", "state": { "is": "running", "port": 20001 },
          "ended": { "id": "wrk_1", "end": { "how": "backed_up", "bytes": 7, "sha256": "0f" } } },
        { "id": "svc_3", "state": { "is": "stopped", "why": "it ended" }, "ended": { "id": "wrk_2", "end": { "how": "restored" } } },
        { "id": "svc_4", "state": { "is": "failed", "why": "it never listened" },
          "ended": { "id": "wrk_3", "end": { "how": "failed", "why": "no such bucket" } } },
        { "id": "svc_5", "state": { "is": "removed" } },
    ] });
    let read: ServicesReport = read(report.clone());
    assert_eq!(serde_json::to_value(&read).unwrap(), report);
    let shown = format!("{read:?}").to_lowercase();
    for secret in ["password", "variable", "key", "secret"] {
        assert!(!shown.contains(secret), "{secret}: {shown}");
    }
}

/// One new word costs the service it is about, and never the others named beside it.
#[test]
fn a_word_of_a_later_release_costs_one_service_and_not_the_whole_message() {
    let mut said = told();
    let known = said["services"][0].clone();
    said["services"][0]["check"] = json!({ "by": "grpc", "port": 1, "name": "health" });
    said["services"][0]["work"]["task"] = json!({ "kind": "start_anew", "backup_at": "/dump" });
    said["services"].as_array_mut().unwrap().push(known.clone());
    let services = read::<AgentServices>(said).services;
    assert_eq!(services[0].check, ServiceCheck::Unknown);
    assert_eq!(services[0].work.as_ref().map(|work| &work.task), Some(&ServiceTask::Unknown));
    assert_eq!(services[1], read(known));

    let report: ServicesReport = read(json!({ "server": "srv_a", "services": [
        { "id": "svc_1", "state": { "is": "moving", "to": "srv_b" } },
        { "id": "svc_2", "state": { "is": "starting", "step": "warming" },
          "ended": { "id": "wrk_1", "end": { "how": "partly", "bytes": 1 } } },
        { "id": "svc_3", "state": { "is": "removed" } },
    ] }));
    let states: Vec<_> = report.services.iter().map(|service| service.state.clone()).collect();
    let starting = ServiceState::Starting { step: StartStep::Unknown, why: None };
    assert_eq!(states, [ServiceState::Unknown, starting, ServiceState::Removed]);
    assert_eq!(report.services[1].ended.as_ref().map(|ended| &ended.end), Some(&ServiceWorkEnd::Unknown));
}

#[test]
fn why_a_server_cannot_start_a_service_is_cut_as_it_is_read() {
    let mut said = told();
    said["services"][0]["cannot_start"] = json!("x".repeat(100_000));
    let why = read::<AgentServices>(said).services[0].cannot_start.clone();
    assert_eq!(why.map(|why| why.len()), Some(300));
}

/// Reads `before`, which today's release writes, and writes it again the same, byte for byte.
fn unchanged<T: Serialize + DeserializeOwned>(before: &str) -> T {
    let read: T = serde_json::from_str(before).unwrap();
    assert_eq!(serde_json::to_string(&read).unwrap(), before);
    read
}

#[test]
fn what_the_release_before_services_writes_reads_as_none_and_is_written_as_it_was() {
    let table: RoutingTable = unchanged(
        r#"{"routes":[{"host":"shop.weft.app","project":"prj_1","revision":"rev_1","environment":"production"}],"key":"ed25519:0f","calls":{"team":"tem_1","projects":[],"networks":[],"apps":[]},"names":{"prj_1":"shop"}}"#,
    );
    assert_eq!(table.services, None);
    let hello: AgentHello = unchanged(r#"{"server":"srv_a","runs":true,"takes_memory":true}"#);
    assert!(!hello.runs_services);
    // `callers.json` and `callers-held.json` alike.
    let ports: CallerPorts = unchanged(r#"{"ports":[{"port":20001,"revision":"rev_1"}]}"#);
    assert!(ports.services.is_empty());

    assert_eq!(unchanged::<AgentServices>("{}"), AgentServices::default());
    assert_eq!(unchanged::<RoutedServices>("{}"), RoutedServices::default());
    assert_eq!(unchanged::<ServicePorts>("{}"), ServicePorts::default());
    assert!(unchanged::<ServicesReport>(r#"{"server":"srv_a"}"#).services.is_empty());
}

/// The router of the release before reads `ports` alone and writes back what it read, so what it says it holds never
/// names a service's port.
#[test]
fn a_services_port_is_never_among_the_callers() {
    let one =
        r#"{"port":20002,"service":"svc_1","project":"prj_1","environment":"preview","revision":"rev_1"}"#;
    let listed: CallerPorts =
        unchanged(&format!(r#"{{"ports":[{{"port":20001,"revision":"rev_1"}}],"services":[{one}]}}"#));
    assert_eq!(listed.ports.iter().map(|port| port.port).collect::<Vec<_>>(), [20001]);
    assert_eq!(listed.services.iter().map(|port| port.port).collect::<Vec<_>>(), [20002]);
}

#[test]
fn a_table_names_a_service_who_may_call_it_and_from_where() {
    let services = json!({
        "to_run": "0f",
        "services": [{ "id": "svc_1", "name": "shop-db", "port": 5432, "server": "srv_a", "links": [
            { "project": "prj_1", "environment": "production" },
        ] }],
        "callers": [{ "project": "prj_1", "environment": "production", "servers": ["srv_a", "srv_b"] }],
        "servers": [{ "id": "srv_b", "address": "203.0.113.7", "router_key": "ed25519:0f" }],
    });
    let table: RoutingTable = read(json!({ "routes": [], "services": services }));
    assert_eq!(serde_json::to_value(&table).unwrap()["services"], services);
    let named = table.services.unwrap();
    assert_eq!(named.services[0].links[0].environment, RouteEnvironment::Production);
}

#[test]
fn a_table_has_room_for_a_services_address_and_one_from_before_has_none() {
    let before = r#"{"services":[{"id":"svc_1","name":"shop-db","port":5432,"server":"srv_a"}]}"#;
    assert_eq!(unchanged::<RoutedServices>(before).services[0].address, None);
    let mut address = json!({
        "host": "agents-k3vq9x2m.weft.cx", "sign_in_name": "opencode", "query_parameter": "auth_token",
        "digest": "0f", "published": ["203.0.113.7", "2001:db8::7"],
    });
    let service = |address: &Value| json!({ "id": "svc_1", "name": "agents", "port": 4096, "server": "srv_a", "address": address });
    let named: RoutedService = read(service(&address));
    assert_eq!(serde_json::to_value(&named).unwrap(), service(&address));
    // A program that takes no query parameter, at a name not published yet.
    for absent in ["query_parameter", "published"] {
        address.as_object_mut().unwrap().remove(absent);
    }
    let named: RoutedService = read(service(&address));
    assert_eq!(serde_json::to_value(&named).unwrap(), service(&address));
}
