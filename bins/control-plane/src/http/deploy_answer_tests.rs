//! What a deploy is refused with, each in its own words and the first that holds, and what it keeps of an earlier one.

use weft_domain::{GitHubIds, MOST_WAITING_JOBS, Revision};
use weft_ports::{JobQueue as _, JobQueueError};

use super::*;

impl Shop {
    /// How many deployments there are of shop, and how many of its builds wait.
    async fn queued(&self) -> (usize, usize) {
        let made = self.state.deployments.revisions(&self.project.id).await.unwrap().len();
        (made, self.state.jobs.open(&self.project.id).await.unwrap())
    }

    /// What a deploy of `body` is refused with, and that nothing of it is there.
    async fn no_deploy(&self, body: &Value, status: StatusCode, why: &str) {
        let before = self.queued().await;
        let (given, said) = self.ask(Method::POST, DEPLOYS, Some(body.clone())).await;
        assert_eq!((given, said["message"].as_str()), (status, Some(why)), "{body}: {said}");
        assert_eq!(self.queued().await, before, "{body}");
    }

    async fn deployed(&self, body: Value) -> Revision {
        let (status, made) = self.ask(Method::POST, DEPLOYS, Some(body)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{made}");
        let id = RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
        self.state.deployments.revision(&self.project.id, &id).await.unwrap().unwrap()
    }
}

/// Everything is wrong with it at once, and put right one after another.
#[tokio::test]
async fn refuses_a_deploy_for_the_first_of_all_that_is_wrong_with_it_and_queues_nothing() {
    let (mut shop, _) = Shop::live().await;
    for _ in 0..MOST_WAITING_JOBS - shop.queued().await.1 {
        shop.deployed(json!({})).await;
    }
    let unbilled = shop.app.clone();
    shop.state = shop.state.with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
    shop.app = router(shop.state.clone());
    let takedown = Some(json!({"reason": "Phishing"}));
    assert!(shop.ask(Method::POST, "/v1/abuse/takedowns/shop", takedown).await.0.is_success());
    let down =
        weft_application::takedown_refusal(&*shop.state.reports, &shop.project).await.unwrap().unwrap();

    let no_deploy =
        "invalid deploy request: invalid type: integer `1`, expected a string at line 1 column 11";
    shop.no_deploy(&json!({"branch": 1}), StatusCode::BAD_REQUEST, no_deploy).await;
    let mut body = json!({"branch": "-b", "commit": "-c", "upload": "upl_1"});
    let nowhere = "/v1/projects/no-shop/deployments";
    let (status, said) = shop.ask(Method::POST, nowhere, Some(body.clone())).await;
    assert_eq!((status, &said["message"]), (StatusCode::NOT_FOUND, &json!("no project called no-shop")));
    shop.no_deploy(&body, StatusCode::FORBIDDEN, &down).await;
    assert!(shop.ask(Method::DELETE, "/v1/abuse/takedowns/shop", None).await.0.is_success());
    let plan = weft_domain::NeedsPlan::FirstAppLive.to_string();
    shop.no_deploy(&body, StatusCode::PAYMENT_REQUIRED, &plan).await;
    // Of a control plane that does not bill.
    shop.app = unbilled;
    let both = weft_domain::UploadRefused::CommitAndUpload.to_string();
    shop.no_deploy(&body, StatusCode::BAD_REQUEST, &both).await;
    body.as_object_mut().unwrap().remove("upload");
    let full = JobQueueError::Full(MOST_WAITING_JOBS).to_string();
    shop.no_deploy(&body, StatusCode::CONFLICT, &full).await;
    let claimed = agent(&shop.app, "/v1/agent/claim", json!({"server": "srv_1"})).await.1;
    let path = format!("/v1/agent/jobs/{}/report", claimed["job"]["id"].as_str().unwrap());
    let ended = json!({"server": "srv_1", "succeeded": false, "error": "exit 1"});
    assert_eq!(agent(&shop.app, &path, ended).await.0, StatusCode::OK);
    shop.no_deploy(&body, StatusCode::BAD_REQUEST, "`-b` is not a branch name git allows").await;
    body["branch"] = json!("main");
    let no_commit = "`-c` is not a commit id: a commit is its full id, 40 (or 64) hexadecimal characters";
    shop.no_deploy(&body, StatusCode::BAD_REQUEST, no_commit).await;
    body["commit"] = json!("c".repeat(40));
    shop.deployed(body).await;
}

#[tokio::test]
async fn another_teams_project_is_none_that_can_be_deployed() {
    let shop = Shop::new().await;
    let theirs = TeamId::parse("team_hubot").unwrap();
    shop.state.accounts().add_member(&theirs, "hubot").await.unwrap();
    let jar = cookie(&signed_in(&shop.state, "hubot").await);
    let headers = [(header::COOKIE, jar.as_str()), (header::ORIGIN, "http://cp.weft.test")];
    let sent = send(&shop.app, Method::POST, DEPLOYS, &headers, None).await;
    let said: Value = serde_json::from_slice(&sent.body).unwrap();
    assert_eq!((sent.status, &said["message"]), (StatusCode::NOT_FOUND, &json!("no project called shop")));
    assert_eq!(shop.queued().await, (0, 0));
}

#[tokio::test]
async fn keeps_what_an_earlier_deployment_of_the_commit_was_told_of_it() {
    let shop = Shop::new().await;
    let commit = "c".repeat(40);
    let mut pushed = shop.deployed(json!({"commit": commit})).await;
    assert_eq!((&pushed.github, &pushed.commit_message), (&None, &None), "nobody has said anything of it");
    pushed.id = RevisionId::parse("rev_pushed").unwrap();
    pushed.github = Some(GitHubIds::new(Some(7), Some("octocat"), Some(12)));
    pushed.commit_message = Some("Sell shoes".to_owned());
    shop.state.deployments.add_revision(pushed.clone()).await.unwrap();
    let again = shop.deployed(json!({"commit": commit})).await;
    assert_eq!((&again.github, &again.commit_message), (&pushed.github, &pushed.commit_message));
    let other = shop.deployed(json!({"commit": "d".repeat(40)})).await;
    assert_eq!(other.commit_message, None);
}
