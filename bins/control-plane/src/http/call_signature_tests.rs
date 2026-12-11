//! A call's signature read and checked (decision 0181): every way a call can be changed, replayed or half signed.

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use weft_adapter_crypto::{Ed25519Signer, sha256_hex};
use weft_domain::call_key::{Call, CallSignature, FRESH_FOR_MS, KEY_HEADER, SIGNATURE_HEADER};
use weft_ports::Signer;

use super::presented;

const NOW: u64 = 1_797_011_518_000;
const PATH: &str = "/v1/agent/jobs/job_1/renew?server=srv_1";
const BODY: &str = r#"{"server":"srv_1"}"#;
const BEARER: &str = "Bearer wsa1.key";

/// The headers that sign a call as `key` at `at_ms`, as the agent's do: what other tests sign their calls with.
pub(in crate::http) fn sign(
    key: &Ed25519Signer,
    method: &str,
    path: &str,
    body: &[u8],
    authorization: &str,
    at_ms: u64,
) -> [(&'static str, String); 2] {
    let body_sha256 = sha256_hex(body);
    let message = Call { method, path, at_ms, body_sha256: &body_sha256, authorization }.message();
    let signed = CallSignature { at_ms, signature: key.sign(&message) };
    [(KEY_HEADER, key.public_key()), (SIGNATURE_HEADER, signed.write())]
}

fn request(headers: &[(&str, String)], body: &str) -> Request {
    let request = Request::post(PATH).header(AUTHORIZATION, BEARER);
    let request = headers.iter().fold(request, |request, (name, value)| request.header(*name, value));
    request.body(Body::from(body.to_owned())).unwrap()
}

async fn refusal(request: Request) -> String {
    let refused = presented(request, NOW).await.expect_err("refused");
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    let body = axum::body::to_bytes(refused.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice::<serde_json::Value>(&body).unwrap()["message"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn reads_the_key_a_call_is_signed_with_and_hands_its_body_on() {
    let key = Ed25519Signer::ephemeral();
    let signed = sign(&key, "POST", PATH, BODY.as_bytes(), BEARER, NOW - 1_000);
    let (request, presented) = presented(request(&signed, BODY), NOW).await.unwrap();
    assert_eq!(presented, Some(key.public_key()));
    let body = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap();
    assert_eq!(body, BODY.as_bytes(), "the handler reads the body the signature covered");
}

#[tokio::test]
async fn a_call_with_no_signature_is_unsigned() {
    let (_, presented) = presented(request(&[], BODY), NOW).await.unwrap();
    assert_eq!(presented, None);
}

#[tokio::test]
async fn refuses_half_a_signature_or_one_it_cannot_read() {
    let key = Ed25519Signer::ephemeral();
    let [named, signed] = sign(&key, "POST", PATH, BODY.as_bytes(), BEARER, NOW);
    for headers in [vec![named.clone()], vec![signed.clone()]] {
        assert!(refusal(request(&headers, BODY)).await.contains("both, or neither"));
    }
    let unreadable = [
        vec![named.clone(), (SIGNATURE_HEADER, "soon.AQI".to_owned())],
        vec![(KEY_HEADER, "rsa:00".to_owned()), signed.clone()],
    ];
    for headers in unreadable {
        assert!(refusal(request(&headers, BODY)).await.contains("<milliseconds>.<base64url signature>"));
    }
}

#[tokio::test]
async fn refuses_a_call_signed_more_than_five_minutes_from_the_control_planes_clock() {
    let key = Ed25519Signer::ephemeral();
    for at in [NOW - FRESH_FOR_MS - 1, NOW + FRESH_FOR_MS + 1] {
        let signed = sign(&key, "POST", PATH, BODY.as_bytes(), BEARER, at);
        let said = refusal(request(&signed, BODY)).await;
        assert!(said.contains("more than five minutes from the control plane's clock"), "{said}");
    }
    let edge = sign(&key, "POST", PATH, BODY.as_bytes(), BEARER, NOW - FRESH_FOR_MS);
    assert!(presented(request(&edge, BODY), NOW).await.is_ok(), "five minutes is not more");
}

/// A signature read off the wire, put on another call: another method, path, query, body or key, or the same call
/// signed by someone else with the key named.
#[tokio::test]
async fn refuses_a_signature_moved_to_another_call_or_key() {
    let (key, thief) = (Ed25519Signer::ephemeral(), Ed25519Signer::ephemeral());
    let others = [
        sign(&key, "GET", PATH, BODY.as_bytes(), BEARER, NOW),
        sign(&key, "POST", "/v1/agent/jobs/job_2/renew?server=srv_1", BODY.as_bytes(), BEARER, NOW),
        sign(&key, "POST", "/v1/agent/jobs/job_1/renew?server=srv_2", BODY.as_bytes(), BEARER, NOW),
        sign(&key, "POST", PATH, br#"{"server":"srv_2"}"#, BEARER, NOW),
        sign(&key, "POST", PATH, BODY.as_bytes(), "Bearer wsa1.other", NOW),
    ];
    for signed in others {
        assert!(refusal(request(&signed, BODY)).await.contains("does not match the call"));
    }
    let [_, by_thief] = sign(&thief, "POST", PATH, BODY.as_bytes(), BEARER, NOW);
    let named_as_ours = [(KEY_HEADER, key.public_key()), by_thief];
    assert!(refusal(request(&named_as_ours, BODY)).await.contains("signed by someone else"));
}

#[tokio::test]
async fn refuses_a_body_past_what_a_call_may_carry() {
    let key = Ed25519Signer::ephemeral();
    let body = "x".repeat(2 * 1024 * 1024 + 1);
    let signed = sign(&key, "POST", PATH, body.as_bytes(), BEARER, NOW);
    let refused = presented(request(&signed, &body), NOW).await.expect_err("refused");
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
}
