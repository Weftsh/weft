//! An app that moved here is asked for at the router's first look, though its name leads to the server it left until this
//! one has its certificate (decision 0071, `specs/tla/MovedCertificates.tla`): that server passes the challenge on here.

use serde_json::json;

use super::gate_tests::{OTHER, PASS, Rig};

/// Both servers have a public address, so the name plainly leads to the other one. Its table says `arrived` until this
/// server has said that the app runs, and nothing of the move after that but for the server that forwards here.
#[tokio::test]
async fn an_app_that_moved_here_is_asked_for_at_the_first_look_before_and_after_it_runs() {
    for moving in [json!({"part": "arrived", "id": "mov_1"}), json!(null)] {
        let rig = Rig::new(true, &[OTHER]);
        rig.told(|table| {
            table["forwarders"] = json!([OTHER]);
            table["routes"][0]["moving"] = moving.clone();
        });
        assert_eq!(rig.asked_over(PASS).await, [0], "the route says {moving}");
    }
}

/// The certificate asked for as the app arrived is not asked for again once it runs; and no order was refused for a name
/// that leads to the other server, which would hold up the next.
#[tokio::test]
async fn an_app_that_starts_here_after_its_first_look_keeps_its_one_order() {
    let rig = Rig::new(true, &[OTHER]);
    rig.told(|table| {
        table["forwarders"] = json!([OTHER]);
        table["routes"][0]["moving"] = json!({"part": "arrived", "id": "mov_1"});
    });
    assert_eq!(rig.asked_over(PASS).await, [0]);
    rig.told(|table| table["routes"][0]["moving"] = json!(null));
    assert_eq!(rig.asked_over(PASS * 6).await, [] as [u64; 0]);
}
