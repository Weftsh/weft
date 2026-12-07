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
