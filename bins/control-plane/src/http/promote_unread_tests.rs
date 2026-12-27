//! What a promote and a rollback answer, and what the log says, where not all that their answer shows can be read.

use tracing::Level;
use weft_adapter_fakes::RecordingControlPlaneLog;

use super::*;
use crate::posthog_logs::send_on;
use crate::telemetry::subscriber;

const FELL_BACK: &str =
    "could not read all that a move of production shows, so it goes by the little it needs";
const NO_WORDS: &str =
    "could not read what the servers say they serve, so a move of production answers without it";
const NOT_AGAIN: &str =
    "could not read production again after somebody else moved it too, so the answer is as before";
const DOMAINS: &str = "the fake domains were told to fail";
const WORDS: &str = "the fake app states were told to fail";

impl Shop {
    /// What moving production by `path` answers, and the log's warnings meanwhile, each with its fields.
    async fn logged(&self, path: &str) -> (StatusCode, Value, Vec<String>) {
        let (subscriber, _events, switch) = subscriber();
        let kept = switch.on(Level::WARN).unwrap();
        let here = tracing::subscriber::set_default(subscriber);
        let (status, answer) = self.ask(Method::POST, path, None).await;
        // The last holds on the lines: `send_on` ends once they are sent.
        drop((here, switch));
        let log = RecordingControlPlaneLog::default();
        send_on(kept, log.clone()).await;
        let said = log.sent().iter().map(|line| format!("{} {:?}", line.message(), line.fields())).collect();
        (status, answer, said)
    }
}

/// That `said` is one line for each of `expected`, a message and its error, of a team and of `project` by its id: its name
/// may not leave with a line (decision 0252), and the team is not said to a test, which has replaced it by a word.
fn says_only(said: &[String], project: &Project, expected: &[(&str, &str)]) {
    assert_eq!(said.len(), expected.len(), "{said:?}");
    let of = format!("(\"project\", Text(\"{}\"))", project.id);
    for (line, (message, error)) in said.iter().zip(expected) {
        assert!(line.starts_with(message) && line.contains(error), "{line}");
        assert!(line.contains("(\"team\", ") && line.contains(&of), "{line}");
    }
}

#[tokio::test]
async fn says_no_switching_where_its_server_serves_it_though_not_all_can_be_read_and_logs_why() {
    let (shop, [first, second]) = Shop::live().await;
    shop.state.custom_domains.fail(true);
    for (path, id) in [(ROLLBACK.to_owned(), &first), (promote(&second), &second)] {
        shop.says("srv_1", id, None).await;
        let (status, answer, said) = shop.logged(&path).await;
        assert_eq!((status, &answer["id"]), (StatusCode::OK, &json!(id)), "{answer}");
        assert_eq!(answer.get("switching"), None, "srv_1 says it serves this one: {answer}");
        says_only(&said, &shop.project, &[(FELL_BACK, DOMAINS)]);
    }
    // Its word is of the second still.
    let (status, answer, _) = shop.logged(&promote(&first)).await;
    assert_eq!((status, &answer["switching"]), (StatusCode::OK, &json!("srv_1")), "{answer}");
}

#[tokio::test]
async fn moves_production_where_the_servers_words_cannot_be_read_and_logs_that_too() {
    let (shop, [first, second]) = Shop::live().await;
    shop.state.app_states.fail(true);
    for (path, id) in [(ROLLBACK.to_owned(), &first), (promote(&second), &second)] {
        shop.says("srv_1", id, None).await;
        let (status, answer, said) = shop.logged(&path).await;
        assert_eq!((status, &answer["id"]), (StatusCode::OK, &json!(id)), "{answer}");
        assert_eq!(answer["switching"], "srv_1", "nobody could read what it says: {answer}");
        says_only(&said, &shop.project, &[(FELL_BACK, WORDS), (NO_WORDS, WORDS)]);
    }
}

#[tokio::test]
async fn logs_nothing_of_a_project_that_is_not_there_nor_where_all_can_be_read() {
    let (shop, [first, _]) = Shop::live().await;
    for path in ["/v1/projects/no-shop/rollback", "/v1/projects/no-shop/deployments/rev_1/promote"] {
        let (status, answer, said) = shop.logged(path).await;
        assert_eq!(
            (status, &answer["message"]),
            (StatusCode::NOT_FOUND, &json!("no project called no-shop"))
        );
        assert_eq!(said, [""; 0], "{path}");
    }
    assert_eq!(shop.logged(&promote(&first)).await.2, [""; 0]);
}

/// A removal moves production on too. With one between the reads and the write the answer is read again, which fails here.
#[tokio::test]
async fn logs_that_it_could_not_read_again_and_answers_by_what_it_read_before() {
    for rolls_back in [false, true] {
        let mut in_between = 0;
        for read in 1..=12 {
            let (shop, [first, _]) = Shop::live().await;
            shop.says("srv_1", &first, None).await;
            shop.state.custom_domains.fail(true);
            shop.state.deployments.remove_after(read, &shop.project.id, "main");
            let path = if rolls_back { ROLLBACK.to_owned() } else { promote(&first) };
            let (status, answer, said) = shop.logged(&path).await;
            // Removed before it was read, it is refused, as everywhere.
            if status != StatusCode::OK || said.len() == 1 {
                continue;
            }
            says_only(&said, &shop.project, &[(FELL_BACK, DOMAINS), (NOT_AGAIN, DOMAINS)]);
            assert_eq!((&answer["id"], answer.get("switching")), (&json!(first), None), "{answer}");
            in_between += 1;
        }
        assert!(in_between > 0, "rolls back: {rolls_back}");
    }
}
