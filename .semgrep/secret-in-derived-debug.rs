// ruleid: secret-in-derived-debug
#[derive(Debug, Clone)]
pub struct Config {
    pub server: String,
    pub token: String,
}

// ruleid: secret-in-derived-debug
#[derive(Clone, Debug)]
struct Bucket {
    key: String,
    secret_key: Option<String>,
}

// ok: secret-in-derived-debug
#[derive(Debug, Clone)]
pub struct Account {
    pub sealed_token: Vec<u8>,
}

// ok: secret-in-derived-debug
#[derive(Debug)]
pub struct Clone<'a> {
    pub token: Option<&'a RepoToken>,
}

// ok: secret-in-derived-debug
#[derive(Clone)]
pub struct Hidden {
    pub token: String,
}
