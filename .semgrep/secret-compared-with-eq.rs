fn allowed(given: &str, token: &str, request: &Request) -> bool {
    // ruleid: secret-compared-with-eq
    let a = given == token;
    // ruleid: secret-compared-with-eq
    let b = request.signature != expected(request);
    // ok: secret-compared-with-eq
    let c = auth.verify(request.body(), &request.signature);
    // ok: secret-compared-with-eq
    let d = given.len() == 32;
    a && b && c && d
}

fn dressed(given: &str, expected: Option<&str>, token: &str, config: &Config, wanted: &Key) -> bool {
    // ruleid: secret-compared-with-eq
    let a = token.as_bytes() == given.as_bytes();
    // ruleid: secret-compared-with-eq
    let b = given == *token;
    // ruleid: secret-compared-with-eq
    let c = Some(token) == expected;
    // ruleid: secret-compared-with-eq
    let d = expected != config.token.as_deref();
    // ruleid: secret-compared-with-eq
    let e = given.eq(config.api_key());
    // ruleid: secret-compared-with-eq
    let f = given == format!("Bearer {token}");
    // ruleid: secret-compared-with-eq
    let g = &wanted.server_key.as_str() == &given;
    // ruleid: secret-compared-with-eq
    let h = given == config.passphrase;
    // ok: secret-compared-with-eq
    let i = config.key == given;
    // ok: secret-compared-with-eq
    let j = given.state == wanted.state && given.code == wanted.code;
    // ok: secret-compared-with-eq
    let k = config.token.is_some() == expected.is_some();
    // ok: secret-compared-with-eq
    let l = given.token_id == wanted.token_id;
    a && b && c && d && e && f && g && h && i && j && k && l
}
