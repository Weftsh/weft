//! ChatGPT's page (decision 0241): known by its one address, and let in to read and never more, wherever that is asked. The
//! page that asks is not alone in holding it: what comes back from GitHub and what a code says are held to it too. And a
//! demo's code, whose client reads wherever it is, beside a person's.

use super::*;
use crate::{ClientAccess, GitHubAccount, GitHubLogin, Readable};

const CHATGPT: &str = "https://chatgpt.com/connector_platform_oauth_redirect";
const CLAUDE: &str = "https://claude.ai/api/mcp/auth_callback";
const HERE: &str = "http://127.0.0.1:53682/callback";
const RESOURCE: &str = "https://weft.example/v1/mcp";
const ISSUER: &str = "https://weft.example";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

/// A sign-in at `redirect` of one client that registered all three.
fn at(redirect: &str) -> Authorization {
    let id = McpClient::register(Some("ChatGPT"), &[CHATGPT, CLAUDE, HERE]).unwrap().id();
    let ask = AuthorizationAsk {
        response_type: Some("code"),
        client_id: Some(&id),
        redirect_uri: Some(redirect),
        code_challenge: Some(CHALLENGE),
        code_challenge_method: Some("S256"),
        ..AuthorizationAsk::default()
    };
    authorize(&ask, &[RESOURCE], ISSUER).unwrap()
}

#[test]
fn chatgpt_is_known_by_its_one_address_and_sends_the_browser_to_no_other_product() {
    let to = Redirect::parse(CHATGPT).unwrap();
    assert_eq!((to.site(), to.place()), (Some("chatgpt.com"), "chatgpt.com".to_owned()));
    assert_eq!(to.origins(), ["https://chatgpt.com"]);
    assert_eq!(Redirect::parse(CLAUDE).unwrap().origins(), ["https://claude.ai", "https://claude.com"]);
    for like in [
        "https://chatgpt.com/connector/oauth/abc",
        "https://chatgpt.com/connector_platform_oauth_redirect/",
        "https://chatgpt.com/connector_platform_oauth_redirect?a=b",
        "https://chatgpt.com/connector_platform_oauth_redirect#a",
        "https://chatgpt.com/Connector_platform_oauth_redirect",
        "https://ChatGPT.com/connector_platform_oauth_redirect",
        "http://chatgpt.com/connector_platform_oauth_redirect",
        "https://chatgpt.com:443/connector_platform_oauth_redirect",
        "https://chatgpt.com.evil.example/connector_platform_oauth_redirect",
        "https://chatgpt.com@evil.example/connector_platform_oauth_redirect",
        "https://chat.openai.com/connector_platform_oauth_redirect",
    ] {
        assert_eq!(Redirect::registered(like), None, "{like}");
    }
}

/// By where the code goes, for one and the same client.
#[test]
fn everything_is_refused_at_chatgpts_address_after_github_and_at_the_exchange() {
    for (redirect, access, stands) in [
        (CHATGPT, ClientAccess::Full, false),
        (CHATGPT, ClientAccess::Read(Readable::Every), true),
        (CLAUDE, ClientAccess::Full, true),
        (HERE, ClientAccess::Full, true),
    ] {
        let authorization = at(redirect);
        let asked = ClientAsked::new(&authorization, RESOURCE.to_owned(), &access);
        assert_eq!(asked.again(&[RESOURCE], ISSUER).is_some(), stands, "{redirect} {access:?}");

        let person = GitHubAccount::new(1, GitHubLogin::parse("octocat").unwrap());
        let by = Allowed { person: &person, team: "team_1", access: &access };
        let code = IssuedCode::new(&authorization, by, Timestamp::from_millis(0), "n1".to_owned());
        let ask = TokenAsk {
            client_id: Some(&code.client),
            redirect_uri: Some(&code.redirect),
            ..TokenAsk::default()
        };
        let exchanged = exchange(&code, &ask, CHALLENGE, Timestamp::from_millis(1));
        assert_eq!(exchanged.is_ok(), stands, "{redirect} {access:?}: {exchanged:?}");
    }
}

fn persons() -> IssuedCode {
    let person = GitHubAccount::new(1, GitHubLogin::parse("octocat").unwrap());
    let by = Allowed { person: &person, team: "team_1", access: &ClientAccess::Full };
    IssuedCode::new(&at(HERE), by, Timestamp::from_millis(0), "n1".to_owned())
}

fn demos(redirect: &str) -> IssuedCode {
    IssuedCode::for_the_demo(&at(redirect), Timestamp::from_millis(0), "n1".to_owned())
}

/// And for what is wrong with it, it is refused as a person's is.
#[test]
fn a_demos_code_reads_at_every_redirect_and_is_refused_for_what_is_wrong_with_it() {
    for redirect in [CHATGPT, CLAUDE, HERE] {
        let code = demos(redirect);
        assert_eq!(code.access(), Some(ClientAccess::Read(Readable::Every)), "{redirect}");
        let ask = TokenAsk {
            client_id: Some(&code.client),
            redirect_uri: Some(&code.redirect),
            ..TokenAsk::default()
        };
        let tried = |code: &IssuedCode, ask: &TokenAsk<'_>, challenge: &str, at: u64| {
            exchange(code, ask, challenge, Timestamp::from_millis(at)).map_err(|why| why.to_string())
        };
        assert_eq!(tried(&code, &ask, CHALLENGE, 59_999), Ok(()), "{redirect}");
        let other = TokenAsk { client_id: Some("wmc1.other"), ..ask };
        let elsewhere = TokenAsk { redirect_uri: Some("http://127.0.0.1:50999/callback"), ..ask };
        let persons = IssuedCode { whom: persons().whom, ..code.clone() };
        for (ask, challenge, at, why) in [
            (&ask, CHALLENGE, 60_000, "ran out"),
            (&other, CHALLENGE, 1, "another client or redirect"),
            (&elsewhere, CHALLENGE, 1, "another client or redirect"),
            (&ask, "another", 1, "verifier does not match"),
        ] {
            let refused = tried(&code, ask, challenge, at).unwrap_err();
            assert!(refused.contains(why), "{redirect}, {why}: {refused}");
            assert_eq!(tried(&persons, ask, challenge, at), Err(refused), "{redirect}");
        }
    }
}

#[test]
fn a_code_is_for_a_person_or_for_the_demo_and_one_that_names_both_or_neither_is_none() {
    let read = |text: &serde_json::Value| serde_json::from_str::<IssuedCode>(&text.to_string());
    let [person, demo] = [persons(), demos(HERE)].map(|code| {
        let text = serde_json::to_value(&code).unwrap();
        assert_eq!(read(&text).unwrap(), code);
        text
    });
    let yes = &person["whom"]["person"];
    assert_eq!((yes["login"].as_str(), &demo["whom"]), (Some("octocat"), &serde_json::json!("demo")));
    for whom in [
        serde_json::json!({"person": yes, "demo": null}),
        serde_json::json!({"demo": null, "person": yes}),
        serde_json::json!({"demo": yes}),
        serde_json::json!(["person", "demo"]),
        serde_json::json!({}),
        serde_json::json!("person"),
        serde_json::json!(""),
        serde_json::json!(null),
    ] {
        let mut text = demo.clone();
        text["whom"] = whom;
        assert!(read(&text).is_err(), "{text}");
    }
    let mut unsaid = demo.clone();
    unsaid.as_object_mut().unwrap().remove("whom");
    assert!(read(&unsaid).is_err(), "{unsaid}");
    // A person beside `whom`, where a code of the release before had them.
    let mut beside = demo;
    beside.as_object_mut().unwrap().extend(yes.as_object().unwrap().clone());
    assert!(read(&beside).is_err(), "{beside}");
    let twice = person.to_string().replacen('{', r#"{"whom":"demo","#, 1);
    assert!(serde_json::from_str::<IssuedCode>(&twice).is_err(), "{twice}");
}
