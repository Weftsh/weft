//! `WEFT_WEB_RISK_KEY` and `WEFT_WEB_RISK_API` (decision 0089): the operator's Google Web Risk key, which turns the
//! reputation check on. The key is never printed, and an error names the setting, never its value.

use crate::config::{ConfigError, api_url};

/// The operator's Web Risk: the reputation check is on.
#[derive(Clone, PartialEq, Eq)]
pub struct WebRiskSettings {
    pub key: String,
    /// Google's own API, unless `WEFT_WEB_RISK_API` names another (the stand-in in `tools/e2e/webrisk.mjs`).
    pub api: Option<String>,
}

impl std::fmt::Debug for WebRiskSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebRiskSettings").field("api", &self.api).finish_non_exhaustive()
    }
}

/// The operator's Web Risk, when its key is set.
pub(crate) fn web_risk(
    get: &impl Fn(&str) -> Option<String>,
) -> Result<Option<WebRiskSettings>, ConfigError> {
    let api = api_url(get, "WEFT_WEB_RISK_API")?;
    let key = get("WEFT_WEB_RISK_KEY").map(|key| key.trim().to_owned()).filter(|key| !key.is_empty());
    Ok(key.map(|key| WebRiskSettings { key, api }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(vars: &[(&str, &str)]) -> Result<Option<WebRiskSettings>, ConfigError> {
        let vars: Vec<(String, String)> =
            vars.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        web_risk(&|name: &str| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()))
    }

    #[test]
    fn is_on_with_a_key_alone_and_off_without_one() {
        assert_eq!(read(&[]), Ok(None));
        assert_eq!(read(&[("WEFT_WEB_RISK_KEY", "  ")]), Ok(None));
        let on =
            read(&[("WEFT_WEB_RISK_KEY", " e2e-web-risk "), ("WEFT_WEB_RISK_API", "http://127.0.0.1:4707/")]);
        let on = on.unwrap().unwrap();
        assert_eq!((on.key.as_str(), on.api.as_deref()), ("e2e-web-risk", Some("http://127.0.0.1:4707")));
    }

    #[test]
    fn never_shows_the_key_and_names_a_setting_it_cannot_read() {
        let on = read(&[("WEFT_WEB_RISK_KEY", "e2e-web-risk")]).unwrap().unwrap();
        assert!(!format!("{on:?}").contains("e2e-web-risk"), "{on:?}");
        let bad = read(&[("WEFT_WEB_RISK_KEY", "e2e-web-risk"), ("WEFT_WEB_RISK_API", "webrisk.example")]);
        assert_eq!(bad, Err(ConfigError::BadApiUrl("WEFT_WEB_RISK_API")));
    }
}
