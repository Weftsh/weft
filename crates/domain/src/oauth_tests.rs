use super::*;
use crate::{ClientAccess, GitHubAccount, ProjectId, Readable};

const RESOURCE: &str = "https://weft.example/v1/mcp";
const REDIRECT: &str = "http://127.0.0.1:53682/callback";
/// 43 characters: the shortest verifier or challenge PKCE allows.
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn authorize(ask: &AuthorizationAsk<'_>, resources: &[&str]) -> Result<Authorization, AuthorizeRefused> {
    super::authorize(ask, resources, "https://weft.example")
}

fn client() -> McpClient {
    McpClient::register(Some("Claude Code"), &[REDIRECT, "http://localhost:3118/oauth/callback"]).unwrap()
}

fn ask(id: &str) -> AuthorizationAsk<'_> {
    AuthorizationAsk {
        response_type: Some("code"),
        client_id: Some(id),
        redirect_uri: Some(REDIRECT),
        code_challenge: Some(CHALLENGE),
        code_challenge_method: Some("S256"),
        state: Some("x&y=z"),
        resource: Some(RESOURCE),
        scope: None,
    }
}

fn sent(refused: Result<Authorization, AuthorizeRefused>) -> String {
    match refused {
        Err(AuthorizeRefused::Sent { to }) => to,
        other => panic!("expected an error sent to the redirect, got {other:?}"),
    }
}

fn code(now: u64) -> IssuedCode {
    let authorization = authorize(&ask(&client().id()), &[RESOURCE]).unwrap();
    let octocat = GitHubAccount::new(1, crate::GitHubLogin::parse("octocat").unwrap());
    let by = Allowed { person: &octocat, team: "team_1", access: &ClientAccess::Full };
    IssuedCode::new(&authorization, by, Timestamp::from_millis(now), "n1".to_owned())
}

fn token<'a>(code: &'a IssuedCode, verifier: &'a str) -> TokenAsk<'a> {
    TokenAsk {
        grant_type: Some("authorization_code"),
        code: Some("sealed"),
        redirect_uri: Some(&code.redirect),
        client_id: Some(&code.client),
        code_verifier: Some(verifier),
        resource: Some(RESOURCE),
    }
}

#[test]
fn takes_a_redirect_a_program_on_the_persons_own_machine_listens_on() {
    for uri in [REDIRECT, "http://localhost:3118/oauth/callback", "http://127.0.0.1:65535/a%2Fb/c-d.e_f~g"] {
        assert_eq!(LoopbackRedirect::parse(uri).map(|r| r.as_str().to_owned()), Ok(uri.to_owned()), "{uri}");
    }
    assert_eq!(LoopbackRedirect::parse(REDIRECT).unwrap().listener(), "127.0.0.1:53682");
    assert_eq!(LoopbackRedirect::parse(REDIRECT).unwrap().origin(), "http://127.0.0.1:53682");
}

#[test]
fn refuses_a_redirect_anywhere_else() {
    for uri in [
        "https://evil.example/cb",
        "http://evil.example:5000/cb",
        "http://127.0.0.1.evil.example:5000/x",
        "http://127.0.0.1:5000@evil.example/x",
        "http://evil.example#@127.0.0.1:5000/x",
        "http://localhost:80/x",
        "http://127.0.0.1:1023/x",
        "http://127.0.0.1:99999/x",
        "http://127.0.0.1:05000/x",
        "http://127.0.0.1/x",
        "http://127.0.0.1:5000",
        "http://[::1]:5000/x",
        "http://[::2]:5000/x",
        "http://127.0.0.1:5000:6000/x",
        "http://0.0.0.0:5000/x",
        "HTTP://127.0.0.1:5000/x",
        "javascript:alert(1)//127.0.0.1:5000/",
        "",
    ] {
        assert_eq!(LoopbackRedirect::parse(uri), Err(ClientRefused::NoRedirect), "{uri}");
    }
}

#[test]
fn refuses_a_redirect_with_a_query_a_fragment_or_a_broken_escape() {
    for uri in [
        "http://127.0.0.1:5000/cb?next=https://evil.example",
        "http://127.0.0.1:5000/cb#fragment",
        "http://127.0.0.1:5000/a%2",
        "http://127.0.0.1:5000/a%zz",
        "http://127.0.0.1:5000/a b",
        "http://127.0.0.1:5000/a\\b",
        "http://127.0.0.1:5000/caf\u{e9}",
    ] {
        assert_eq!(LoopbackRedirect::parse(uri), Err(ClientRefused::NoRedirect), "{uri}");
    }
    let long = format!("http://127.0.0.1:5000/{}", "a".repeat(LONGEST_REDIRECT));
    assert_eq!(LoopbackRedirect::parse(&long), Err(ClientRefused::NoRedirect));
}

#[test]
fn a_client_is_read_back_from_its_id_and_registering_keeps_nothing() {
    let client = client();
    assert!(client.id().starts_with("wmc1."));
    assert_eq!(McpClient::from_id(&client.id()), Ok(client.clone()));
    assert_eq!(client.redirect(REDIRECT).as_ref().map(Redirect::as_str), Some(REDIRECT));
}

#[test]
fn a_sign_in_picks_its_own_port_under_a_redirect_the_client_registered() {
    let client = client();
    let elsewhere = client.redirect("http://127.0.0.1:61000/callback").unwrap();
    assert_eq!(elsewhere.origins(), ["http://127.0.0.1:61000"]);
    assert!(client.redirect("http://localhost:4000/oauth/callback").is_some());
    assert_eq!(client.redirect("http://127.0.0.1:61000/other"), None, "another path");
    assert_eq!(client.redirect("http://localhost:61000/callback"), None, "another host");
    assert_eq!(client.redirect("http://127.0.0.1/callback"), None, "a sign-in names its port");
    let portless = McpClient::register(Some("c"), &["http://127.0.0.1/"]).unwrap();
    assert!(portless.redirect("http://127.0.0.1:33418/").is_some());
}

/// The addresses a client on the web may be sent to are the ones written down, letter for letter (decision 0241).
#[test]
fn a_client_on_the_web_is_known_by_its_exact_address_and_by_nothing_like_it() {
    for (uri, site) in [
        ("https://claude.ai/api/mcp/auth_callback", "claude.ai"),
        ("https://claude.com/api/mcp/auth_callback", "claude.com"),
    ] {
        let client = McpClient::register(Some("Claude"), &[uri]).unwrap();
        assert_eq!(McpClient::from_id(&client.id()).as_ref(), Ok(&client), "{uri}");
        let to = client.redirect(uri).unwrap();
        assert_eq!((to.as_str(), to.site(), to.place()), (uri, Some(site), site.to_owned()));
        assert!(to.origins().contains(&format!("https://{site}")), "{:?}", to.origins());
        assert_eq!(to.answered(&[("code", "a b")], "i", None), format!("{uri}?code=a%20b&iss=i"));
    }
    for uri in [
        "http://claude.ai/api/mcp/auth_callback",
        "https://claude.ai.evil.example/api/mcp/auth_callback",
        "https://evil.example/https://claude.ai/api/mcp/auth_callback",
        "https://claude.ai@evil.example/api/mcp/auth_callback",
        "https://claude.ai:8443/api/mcp/auth_callback",
        "https://claude.ai/api/mcp/auth_callback/",
        "https://claude.ai/api/mcp/auth_callback?to=https://evil.example",
        "https://claude.ai/api/mcp/auth_callback#x",
        "https://claude.ai/api/mcp/auth_callback/../../../redirect",
        "https://claude.ai/",
        "https://Claude.ai/api/mcp/auth_callback",
        "https://claude.ai/api/mcp/Auth_callback",
        "https://www.claude.ai/api/mcp/auth_callback",
        " https://claude.ai/api/mcp/auth_callback",
        "https://insiders.vscode.dev/redirect",
    ] {
        assert_eq!(McpClient::register(Some("Claude"), &[uri]), Err(ClientRefused::NoRedirect), "{uri}");
    }
    // One site's client is sent to no other, and a client on a machine to none of them.
    let claude = McpClient::register(Some("Claude"), &["https://claude.ai/api/mcp/auth_callback"]).unwrap();
    assert_eq!(claude.redirect("https://claude.com/api/mcp/auth_callback"), None);
    assert_eq!(claude.redirect(REDIRECT), None);
    assert_eq!(client().redirect("https://claude.ai/api/mcp/auth_callback"), None);
}

/// A client on the web reads unless its person says more; one on their machine does all they can, as it did, unless it
/// asked to read alone.
#[test]
fn what_a_client_is_offered_first_is_what_it_asked_for_and_no_more() {
    let web = McpClient::register(Some("Claude"), &["https://claude.ai/api/mcp/auth_callback"]).unwrap();
    let here = client();
    for (client, scope, reads) in [
        (&web, None, true),
        (&web, Some("read"), true),
        (&web, Some("team"), true),
        (&here, None, false),
        (&here, Some("team"), false),
        (&here, Some("read"), true),
        (&here, Some("read team"), false),
    ] {
        let id = client.id();
        let uri = client.redirects[0].as_str().to_owned();
        let sent = AuthorizationAsk { redirect_uri: Some(&uri), scope, ..ask(&id) };
        let asked = authorize(&sent, &[RESOURCE]).unwrap();
        assert_eq!(asked.reads_unless_said(), reads, "{uri} {scope:?}");
    }
}

/// What a code lets its client do is what its person chose, and a code that says none of it is worth nothing.
#[test]
fn a_code_carries_what_the_person_chose_and_nothing_more() {
    let chosen = ProjectId::parse("prj_1").unwrap();
    for access in [
        ClientAccess::Full,
        ClientAccess::Read(Readable::Every),
        ClientAccess::Read(Readable::These([chosen].into())),
    ] {
        let id = client().id();
        let authorization = authorize(&ask(&id), &[RESOURCE]).unwrap();
        let octocat = GitHubAccount::new(1, crate::GitHubLogin::parse("octocat").unwrap());
        let by = Allowed { person: &octocat, team: "team_1", access: &access };
        let code = IssuedCode::new(&authorization, by, Timestamp::from_millis(0), "n1".to_owned());
        assert_eq!(code.access(), Some(access));
    }
}

#[test]
fn an_editor_that_also_lists_other_web_redirects_is_registered_with_those_on_the_persons_machine() {
    let asked = [
        "https://insiders.vscode.dev/redirect",
        "https://vscode.dev/redirect",
        "http://127.0.0.1/",
        "http://127.0.0.1:33418/",
        "http://localhost/",
        "http://localhost:33418/",
    ];
    let client = McpClient::register(Some("Visual Studio Code"), &asked).unwrap();
    let kept: Vec<&str> = client.redirects.iter().map(Redirect::as_str).collect();
    assert_eq!(kept, asked[2..]);
    assert_eq!(McpClient::from_id(&client.id()), Ok(client));
}

#[test]
fn a_client_that_gives_no_name_is_called_an_mcp_client() {
    assert_eq!(McpClient::register(None, &[REDIRECT]).unwrap().name, "An MCP client");
    assert_eq!(McpClient::register(Some("  "), &[REDIRECT]).unwrap().name, "An MCP client");
}

#[test]
fn refuses_a_client_with_no_redirects_too_many_or_a_name_that_could_forge_one() {
    assert_eq!(McpClient::register(Some("c"), &[]), Err(ClientRefused::NoRedirect));
    assert_eq!(McpClient::register(Some("c"), &[REDIRECT; 5]), Err(ClientRefused::Redirects));
    assert_eq!(McpClient::register(Some(&"c".repeat(65)), &[REDIRECT]), Err(ClientRefused::Name));
    let turned = "Claude \u{202e}edoC\u{202c}";
    for forged in ["Claude Code\nhttps://evil.example/cb", turned] {
        assert_eq!(McpClient::register(Some(forged), &[REDIRECT]), Err(ClientRefused::Name), "{forged:?}");
    }
    let elsewhere = ["https://evil.example/cb", "http://evil.example:5000/cb"];
    assert_eq!(McpClient::register(Some("c"), &elsewhere), Err(ClientRefused::NoRedirect));
}

#[test]
fn a_client_id_someone_wrote_is_checked_as_registering_would_check_it() {
    for lines in [
        "Claude Code\nhttps://evil.example/cb",
        "Claude Code\nhttp://127.0.0.1:5000/cb\nhttps://evil.example/cb",
    ] {
        let written = format!("wmc1.{}", base64url::encode(lines.as_bytes()));
        assert_eq!(McpClient::from_id(&written), Err(ClientRefused::UnknownClient), "{lines}");
    }
    for id in ["", "wmc1.", "wmc1.!!!", "wmc2.Y2xhdWRl", &client().id().replace("wmc1.", "")] {
        assert!(McpClient::from_id(id).is_err(), "{id}");
    }
    assert_eq!(McpClient::from_id("wmc1.!!!"), Err(ClientRefused::UnknownClient));
}

#[test]
fn authorizes_a_registered_client_with_an_s256_challenge() {
    let client = client();
    let id = client.id();
    let authorization = authorize(&ask(&id), &[RESOURCE]).unwrap();
    assert_eq!(authorization.client, client);
    assert_eq!(authorization.redirect.as_str(), REDIRECT);
    assert_eq!(authorization.challenge, CHALLENGE);
    let iss = "&iss=https%3A%2F%2Fweft.example";
    assert_eq!(authorization.code_back("c 1"), format!("{REDIRECT}?code=c%201{iss}&state=x%26y%3Dz"));
    let no_resource = AuthorizationAsk { resource: None, state: None, ..ask(&id) };
    assert_eq!(
        authorize(&no_resource, &[RESOURCE]).unwrap().code_back("c"),
        format!("{REDIRECT}?code=c{iss}")
    );
    let trailing = AuthorizationAsk { resource: Some("https://weft.example/v1/mcp/"), ..ask(&id) };
    assert!(authorize(&trailing, &[RESOURCE]).is_ok());
}

#[test]
fn shows_rather_than_sends_a_refusal_for_a_client_or_redirect_that_does_not_check_out() {
    let id = client().id();
    let elsewhere = AuthorizationAsk { redirect_uri: Some("http://127.0.0.1:5000/other"), ..ask(&id) };
    assert_eq!(
        authorize(&elsewhere, &[RESOURCE]),
        Err(AuthorizeRefused::Shown(ClientRefused::UnregisteredRedirect))
    );
    let evil = AuthorizationAsk { redirect_uri: Some("https://evil.example/cb"), ..ask(&id) };
    assert_eq!(
        authorize(&evil, &[RESOURCE]),
        Err(AuthorizeRefused::Shown(ClientRefused::UnregisteredRedirect))
    );
    let none = AuthorizationAsk { redirect_uri: None, ..ask(&id) };
    assert_eq!(
        authorize(&none, &[RESOURCE]),
        Err(AuthorizeRefused::Shown(ClientRefused::UnregisteredRedirect))
    );
    let unknown = AuthorizationAsk { client_id: Some("wmc1.!!!"), ..ask(&id) };
    assert_eq!(authorize(&unknown, &[RESOURCE]), Err(AuthorizeRefused::Shown(ClientRefused::UnknownClient)));
    let spaced = AuthorizationAsk { state: Some("a b"), ..ask(&id) };
    assert_eq!(authorize(&spaced, &[RESOURCE]), Err(AuthorizeRefused::Shown(ClientRefused::State)));
    let long = "s".repeat(257);
    let long_state = AuthorizationAsk { state: Some(&long), ..ask(&id) };
    assert_eq!(authorize(&long_state, &[RESOURCE]), Err(AuthorizeRefused::Shown(ClientRefused::State)));
}

#[test]
fn sends_back_to_the_redirect_what_oauth_says_is_wrong_with_the_rest() {
    let id = client().id();
    let implicit = AuthorizationAsk { response_type: Some("token"), ..ask(&id) };
    assert!(
        sent(authorize(&implicit, &[RESOURCE]))
            .starts_with(&format!("{REDIRECT}?error=unsupported_response_type&"))
    );
    let plain = AuthorizationAsk { code_challenge_method: Some("plain"), ..ask(&id) };
    let to = sent(authorize(&plain, &[RESOURCE]));
    assert!(to.starts_with(&format!("{REDIRECT}?error=invalid_request&")), "{to}");
    assert!(to.ends_with("&state=x%26y%3Dz"), "{to}");
    let short = AuthorizationAsk { code_challenge: Some("short"), ..ask(&id) };
    assert!(sent(authorize(&short, &[RESOURCE])).contains("error=invalid_request"));
    let missing = AuthorizationAsk { code_challenge: None, ..ask(&id) };
    assert!(sent(authorize(&missing, &[RESOURCE])).contains("error=invalid_request"));
    let other = AuthorizationAsk { resource: Some("https://other.example/v1/mcp"), ..ask(&id) };
    assert!(sent(authorize(&other, &[RESOURCE])).contains("error=invalid_target"));
}

#[test]
fn a_code_is_exchanged_by_its_own_client_and_redirect_with_its_verifier_before_it_runs_out() {
    let code = code(1_000);
    assert_eq!(code.expires_at, 61_000);
    assert_eq!(token_ask(&token(&code, CHALLENGE), &[RESOURCE]), Ok(()));
    assert_eq!(exchange(&code, &token(&code, CHALLENGE), CHALLENGE, Timestamp::from_millis(60_999)), Ok(()));
}

#[test]
fn refuses_a_code_that_ran_out() {
    let code = code(1_000);
    let refused = exchange(&code, &token(&code, CHALLENGE), CHALLENGE, Timestamp::from_millis(61_000));
    assert!(matches!(refused, Err(TokenRefused::InvalidGrant(_))), "{refused:?}");
}

#[test]
fn refuses_a_code_from_another_client_or_redirect() {
    let code = code(1_000);
    let other = McpClient::register(Some("Other"), &[REDIRECT]).unwrap().id();
    let theirs = TokenAsk { client_id: Some(&other), ..token(&code, CHALLENGE) };
    assert!(matches!(
        exchange(&code, &theirs, CHALLENGE, Timestamp::from_millis(2_000)),
        Err(TokenRefused::InvalidGrant(_))
    ));
    let elsewhere =
        TokenAsk { redirect_uri: Some("http://localhost:3118/oauth/callback"), ..token(&code, CHALLENGE) };
    assert!(matches!(
        exchange(&code, &elsewhere, CHALLENGE, Timestamp::from_millis(2_000)),
        Err(TokenRefused::InvalidGrant(_))
    ));
}

#[test]
fn refuses_a_verifier_whose_challenge_is_not_the_codes() {
    let code = code(1_000);
    let wrong = "F9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
    let refused = exchange(&code, &token(&code, wrong), wrong, Timestamp::from_millis(2_000));
    assert_eq!(refused.map_err(|e| e.error()), Err("invalid_grant"));
}

#[test]
fn a_token_request_holds_every_field_before_its_code_is_opened() {
    let code = code(1_000);
    let refresh = TokenAsk { grant_type: Some("refresh_token"), ..token(&code, CHALLENGE) };
    assert_eq!(token_ask(&refresh, &[RESOURCE]), Err(TokenRefused::UnsupportedGrant));
    for missing in [
        TokenAsk { code: None, ..token(&code, CHALLENGE) },
        TokenAsk { code: Some(""), ..token(&code, CHALLENGE) },
        TokenAsk { redirect_uri: None, ..token(&code, CHALLENGE) },
        TokenAsk { client_id: None, ..token(&code, CHALLENGE) },
        TokenAsk { code_verifier: None, ..token(&code, CHALLENGE) },
        token(&code, "too-short"),
        token(&code, "has a space in it and is long enough to be a verifier otherwise"),
    ] {
        assert_eq!(
            token_ask(&missing, &[RESOURCE]).map_err(|e| e.error()),
            Err("invalid_request"),
            "{missing:?}"
        );
    }
    let other = TokenAsk { resource: Some("https://other.example/v1/mcp"), ..token(&code, CHALLENGE) };
    assert_eq!(token_ask(&other, &[RESOURCE]), Err(TokenRefused::InvalidTarget));
}

#[test]
fn an_issued_code_survives_being_sealed_and_opened() {
    let code = code(1_000);
    let text = serde_json::to_string(&code).unwrap();
    assert_eq!(serde_json::from_str::<IssuedCode>(&text).unwrap(), code);
}
