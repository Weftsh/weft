//! Apps' own keys (decision 0057): each build and app is given `WEFT_TOKEN`, naming its team, project and
//! environment, signed by the control plane, so checking one needs no lookup and an app acts for its own project
//! alone. What a key may do is `AppKey::allows`.

use std::collections::BTreeMap;

use weft_domain::{API_VARIABLE, AppKey, EnvTarget, KEY_VARIABLE, PROJECT_VARIABLE, ProjectSlug, TeamId};
use weft_ports::MessageAuth;

/// Who the key of `project`'s apps in `environment` names: every key the control plane hands out, to a build or with
/// a job it delivers, is made here, so what a key holds is decided in one place.
pub fn app_key(team: &TeamId, project: &ProjectSlug, environment: EnvTarget) -> AppKey {
    AppKey { team: team.clone(), project: project.clone(), environment, generation: 0 }
}

/// Signs and checks app keys under the control plane's key for them.
pub struct AppKeys<'a, M: ?Sized> {
    pub auth: &'a M,
}

impl<M: ?Sized> std::fmt::Debug for AppKeys<'_, M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AppKeys { auth: <hidden> }")
    }
}

impl<M: MessageAuth + ?Sized> AppKeys<'_, M> {
    /// The key for `key`'s team, project and environment: the same for every build of it.
    pub fn issue(&self, key: &AppKey) -> String {
        key.write(&self.auth.sign(&key.message()))
    }

    /// Who a key says its holder is, if the control plane signed it; `None` for anything else.
    pub fn check(&self, key: &str) -> Option<AppKey> {
        let (named, signature) = AppKey::read(key)?;
        self.auth.verify(&named.message(), &signature).then_some(named)
    }

    /// Gives `env`, a build's variables, the app's key, where the API is and the project's name, over anything
    /// already there under those names.
    pub fn give(&self, env: &mut BTreeMap<String, String>, key: &AppKey, api_url: &str) {
        env.insert(KEY_VARIABLE.to_owned(), self.issue(key));
        env.insert(API_VARIABLE.to_owned(), api_url.to_owned());
        env.insert(PROJECT_VARIABLE.to_owned(), key.project.to_string());
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::TestMessageAuth;

    use super::*;

    fn key(team: &str, project: &str, environment: EnvTarget) -> AppKey {
        app_key(&TeamId::parse(team).unwrap(), &ProjectSlug::parse(project).unwrap(), environment)
    }

    #[test]
    fn a_key_it_issued_names_its_team_project_and_environment() {
        let auth = TestMessageAuth::new("secret");
        let keys = AppKeys { auth: &auth };
        let shop = key("team_a", "shop", EnvTarget::Production);
        let issued = keys.issue(&shop);
        assert_eq!(issued, keys.issue(&shop), "the same key for every build");
        assert_eq!(keys.check(&issued), Some(shop));
    }

    #[test]
    fn refuses_a_key_with_another_team_project_or_environment_written_in() {
        let auth = TestMessageAuth::new("secret");
        let keys = AppKeys { auth: &auth };
        let issued = keys.issue(&key("team_a", "shop", EnvTarget::Preview));
        assert_eq!(keys.check(&issued.replace("team_a", "team_b")), None);
        assert_eq!(keys.check(&issued.replace(".shop.", ".blog.")), None);
        assert_eq!(keys.check(&issued.replace("preview", "production")), None);
    }

    #[test]
    fn refuses_a_key_signed_under_another_secret_or_as_a_server() {
        let (ours, theirs) = (TestMessageAuth::new("secret"), TestMessageAuth::new("another"));
        let shop = key("team_a", "shop", EnvTarget::Production);
        assert_eq!(AppKeys { auth: &ours }.check(&AppKeys { auth: &theirs }.issue(&shop)), None);
        let team = TeamId::parse("team_a").unwrap();
        let server = weft_domain::ServerId::parse("srv_1").unwrap();
        let servers = crate::ServerKeys { auth: &ours }.issue(&team, &server);
        assert_eq!(AppKeys { auth: &ours }.check(&servers), None);
    }

    #[test]
    fn gives_a_build_its_key_the_api_and_its_project_over_anything_of_that_name() {
        let auth = TestMessageAuth::new("secret");
        let keys = AppKeys { auth: &auth };
        let shop = key("team_a", "shop", EnvTarget::Production);
        let mut env = BTreeMap::from([
            ("DATABASE_URL".to_owned(), "postgres://db/shop".to_owned()),
            ("WEFT_TOKEN".to_owned(), "left over".to_owned()),
        ]);
        keys.give(&mut env, &shop, "https://cp.example.com");
        assert_eq!(env.get("WEFT_TOKEN"), Some(&keys.issue(&shop)));
        assert_eq!(env.get("WEFT_API_URL").map(String::as_str), Some("https://cp.example.com"));
        assert_eq!(env.get("WEFT_PROJECT").map(String::as_str), Some("shop"));
        assert_eq!(env.get("DATABASE_URL").map(String::as_str), Some("postgres://db/shop"));
    }
}
