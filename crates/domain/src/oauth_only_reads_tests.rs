//! ChatGPT's page (decision 0241): known by its one address, and let in to read and never more, wherever that is asked. The
//! page that asks is not alone in holding it: what comes back from GitHub and what a code says are held to it too.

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
