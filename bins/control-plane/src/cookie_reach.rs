//! How far a preview's own cookies reach, said once as the control plane starts (decision 0173). Weft's own cookies
//! stay with their hosts whatever the domains; an app's are kept to one preview only where the previews domain is on
//! the Public Suffix List, and reach the apps or the control plane where previews share a site with them.

use weft_domain::PreviewSite;

use crate::config::Config;

/// The line the control plane says of its previews domain, beside the apps' domain and its own host.
pub fn said(config: &Config) -> String {
    let control_plane = crate::names_settings::host(&config.public_url).unwrap_or_default();
    let others = [config.platform_domain.as_str(), control_plane.as_str()];
    PreviewSite::of(&config.previews_domain, &others).line(&config.previews_domain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(platform: &str, previews: &str, public_url: &str) -> Config {
        let token = "t".repeat(32);
        let get = |key: &str| match key {
            "WEFT_TOKEN" => Some(token.clone()),
            "WEFT_PLATFORM_DOMAIN" => Some(platform.to_owned()),
            "WEFT_PREVIEWS_DOMAIN" => Some(previews.to_owned()),
            "WEFT_PUBLIC_URL" => Some(public_url.to_owned()),
            _ => None,
        };
        Config::from_env(get).unwrap()
    }

    #[test]
    fn says_previews_under_the_apps_domain_share_its_cookies_and_how_to_part_them() {
        let said = said(&config("apps.example.com", "preview.apps.example.com", "https://cp.example.net"));
        assert!(said.contains("share a site with apps.example.com"), "{said}");
        assert!(said.contains("WEFT_PREVIEWS_DOMAIN"), "{said}");
    }

    #[test]
    fn says_previews_beside_the_control_plane_share_its_site_whatever_its_port() {
        let said = said(&config("apps.example.net", "preview.example.com", "https://cp.example.com:8443/"));
        assert!(said.contains("share a site with cp.example.com"), "{said}");
    }

    #[test]
    fn says_previews_on_a_domain_of_their_own_wait_on_the_public_suffix_list() {
        let said = said(&config("apps.example.com", "example-previews.dev", "https://cp.example.com"));
        assert!(said.contains("a domain of their own") && said.contains("Public Suffix List"), "{said}");
    }

    #[test]
    fn says_previews_on_a_public_suffix_keep_their_cookies_and_an_address_shares_with_nothing() {
        let said = said(&config("apps.example.com", "vercel.app", "http://203.0.113.7:4700"));
        assert!(said.contains("a public suffix: each preview's cookies stay its own"), "{said}");
    }
}
