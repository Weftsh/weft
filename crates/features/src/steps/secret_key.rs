//! `secret-key.feature` (decision 0176): the control plane stopped and started again on its address with other secret
//! keys, its stores as they were; servers calling in with the keys they were given, as their agents do.

use std::collections::BTreeMap;

use cucumber::{given, when};
use weft_application::ServerKeys;
use weft_contracts::SERVER_KEY_HEADER;
use weft_control_plane::rekeying;
use weft_control_plane::secret_keys::{BEFORE, NEXT, SecretKeys};
use weft_domain::{ServerId, TeamId};

use crate::world::Weft;

/// The key each server a scenario plays calls in with, by its id.
#[derive(Debug, Default)]
pub(crate) struct Held(BTreeMap<String, String>);

/// A secret key the scenario names, as hex: its name's bytes, padded to 32.
fn hex(name: &str) -> String {
    let named: String = name.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("{named:0<64}")
}

/// The control plane on `key`, with `beside` named as `WEFT_SECRET_KEY_NEXT` or `_BEFORE`, its stores kept.
async fn started_on(world: &mut Weft, key: &str, beside: Option<(&'static str, &str)>) {
    if world.control_plane.is_none() {
        super::projects::start_control_plane(world, false, false).await;
    }
    let beside = beside.map(|(name, key)| (name, hex(key)));
    let env = |name: &str| beside.as_ref().filter(|(set, _)| *set == name).map(|(_, key)| key.clone());
    let keys = SecretKeys::from_env(Some(&hex(key)), env).expect("the keys").expect("a secret key");
    let state = world.control_plane.as_deref().expect("the control plane").clone().with_secret_keys(keys);
    super::down::started_again(world, state).await;
}

#[given(expr = "the control plane keeps its values under the secret key {string}")]
async fn keeps_under(world: &mut Weft, key: String) {
    started_on(world, &key, None).await;
}

#[when(expr = "it starts again with the secret key {string} and the next key {string} beside it")]
async fn accepting(world: &mut Weft, key: String, next: String) {
    started_on(world, &key, Some((NEXT, &next))).await;
}

#[when(expr = "it starts again with the secret key {string} and the key {string} before it")]
async fn switched(world: &mut Weft, key: String, before: String) {
    started_on(world, &key, Some((BEFORE, &before))).await;
}

#[when("the control plane seals again what is under the key before")]
async fn seals_again(world: &mut Weft) {
    let state = world.control_plane.as_deref().expect("the control plane").clone();
    let keys = state.secret_keys.clone().expect("the control plane holds no secret key");
    rekeying::pass(&state, &keys.sealer).await;
}

/// A server whose install was given its key by the control plane on the key it holds now, and has called in with it.
#[given(expr = "server {word} has called in with the key it was given")]
async fn called_in(world: &mut Weft, server: String) {
    let state = world.control_plane.as_deref().expect("the control plane");
    let id = ServerId::parse(&server).expect("a server's id");
    let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(&TeamId::first(), &id);
    world.secret_key.get_or_insert_with(Box::default).0.insert(server.clone(), key);
    assert_eq!(call_in(world, &server).await, None, "a server on the key it was given is handed nothing");
}

/// The server calls in as its agent does, every few seconds: with the key it holds, and, when it is handed a new one,
/// once more with that.
#[when(expr = "server {word} calls in again")]
async fn calls_in_again(world: &mut Weft, server: String) {
    if let Some(handed) = call_in(world, &server).await {
        world.secret_key.get_or_insert_with(Box::default).0.insert(server.clone(), handed);
        assert_eq!(call_in(world, &server).await, None, "it is handed nothing on the key it was handed");
    }
}

/// `server` asks for work with the key it holds: the key it was handed back, if any.
async fn call_in(world: &Weft, server: &str) -> Option<String> {
    let key = world.secret_key.as_ref().and_then(|held| held.0.get(server)).expect("a server that called in");
    let bearer = format!("Bearer {key}");
    let url = format!("{}/v1/agent/claim", world.api.clone().expect("the control plane is not running"));
    let hello = serde_json::json!({"server": server});
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let mut answer = agent.post(&url).header("Authorization", &bearer).send_json(hello).unwrap();
        let handed = answer.headers().get(SERVER_KEY_HEADER).map(|value| value.to_str().unwrap().to_owned());
        let body = answer.body_mut().read_to_string().unwrap();
        assert_eq!(answer.status().as_u16(), 200, "{body}");
        handed
    })
    .await
    .unwrap()
}
