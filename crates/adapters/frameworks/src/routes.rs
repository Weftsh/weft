//! Each preset's `defaultRoutes` as `@vercel/frameworks` 3.35.1 writes them (decision 0146): what Vercel routes for a
//! site whose build leaves files and no routes of its own. Headers come from the routes before Vercel's
//! filesystem, a path left not found from a route that answers 404 after it, and the fallback from the route that
//! sends every other path to one page.

use weft_domain::{DefaultRoutes, Fallback, PathHeaders};

type Headers = &'static [(&'static str, &'static str)];

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Routes {
    headers: &'static [(&'static str, Headers)],
    not_found: &'static [&'static str],
    fallback: Option<(&'static str, Headers)>,
}

impl Routes {
    pub(crate) fn to_domain(&self) -> DefaultRoutes {
        let pairs = |headers: Headers| headers.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect();
        DefaultRoutes {
            headers: self
                .headers
                .iter()
                .map(|&(src, headers)| PathHeaders { src: src.to_owned(), headers: pairs(headers) })
                .collect(),
            not_found: self.not_found.iter().map(|&src| src.to_owned()).collect(),
            fallback: self
                .fallback
                .map(|(page, headers)| Fallback { page: page.to_owned(), headers: pairs(headers) }),
        }
    }
}

const IMMUTABLE: Headers = &[("cache-control", "max-age=31536000, immutable")];
const PUBLIC_IMMUTABLE: Headers = &[("cache-control", "public, max-age=31536000, immutable")];
const NOT_CACHED: Headers = &[("cache-control", "s-maxage=0")];

/// A single-page app's: every path no file takes is its `index.html` (Preact, Ember, Angular, Polymer, Svelte,
/// UmiJS, Sanity).
pub(crate) const SPA: Routes = Routes { headers: &[], not_found: &[], fallback: Some(("/index.html", &[])) };

/// Create React App's and Ionic React's.
pub(crate) const REACT_SCRIPTS: Routes = Routes {
    headers: &[
        ("/static/(.*)", &[("cache-control", "s-maxage=31536000, immutable")]),
        ("/service-worker.js", NOT_CACHED),
    ],
    not_found: &["/static/(.*)"],
    fallback: Some(("/index.html", NOT_CACHED)),
};

pub(crate) const GATSBY: Routes = Routes {
    headers: &[
        ("^/static/(.*)$", &[("cache-control", "public,max-age=31536000,immutable")]),
        ("^/.*\\.(js|css)$", &[("cache-control", "public,max-age=31536000,immutable")]),
        (
            "^/(sw\\.js|app-data\\.json|.*\\.html|page-data/.*)$",
            &[("cache-control", "public,max-age=0,must-revalidate")],
        ),
    ],
    not_found: &[],
    fallback: None,
};

pub(crate) const DOCUSAURUS_2: Routes = Routes {
    headers: &[
        ("^/[^./]+\\.[0-9a-f]{8}\\.(css|js)$", IMMUTABLE),
        ("^/assets/images/[^/]+-[0-9a-f]{32}\\.(ico|svg|jpg|jpeg|png|gif|webp)$", IMMUTABLE),
        ("^/assets/medias/[^/]+-[0-9a-f]{32}\\.(ogv|wav|mp3|m4a|aac|oga|flac)$", IMMUTABLE),
        ("^/assets/files/[^/]+-[0-9a-f]{32}\\.(pdf|doc|docx|xls|xlsx|zip|rar)$", IMMUTABLE),
        ("^/ideal-img/[^/]+\\.[0-9a-f]{7}\\.\\d+\\.(png|jpe?g|gif)$", IMMUTABLE),
    ],
    not_found: &[],
    fallback: None,
};

pub(crate) const DOJO: Routes = Routes {
    headers: &[("/service-worker.js", NOT_CACHED)],
    not_found: &[],
    fallback: Some(("/index.html", &[])),
};

pub(crate) const VUE: Routes = Routes {
    headers: &[
        ("^/[^/]*\\.(js|txt|ico|json)", &[("cache-control", "max-age=300")]),
        ("^/(img|js|css|fonts|media)/[^/]+\\.[0-9a-f]{8}\\.*", IMMUTABLE),
    ],
    not_found: &[],
    fallback: Some(("/index.html", &[])),
};

pub(crate) const SABER: Routes =
    Routes { headers: &[("/_saber/.*", IMMUTABLE)], not_found: &[], fallback: None };

pub(crate) const STENCIL: Routes = Routes {
    headers: &[
        ("/assets/(.*)", &[("cache-control", "max-age=2592000")]),
        ("/build/p-.*", IMMUTABLE),
        ("/sw.js", &[("cache-control", "no-cache")]),
    ],
    not_found: &[],
    fallback: Some(("/index.html", &[])),
};

pub(crate) const PARCEL: Routes = Routes {
    headers: &[(
        "^/[^./]+\\.[0-9a-f]{8}\\.(css|js|png|jpg|webp|avif|svg)$",
        &[("cache-control", "s-maxage=31536000, immutable")],
    )],
    not_found: &[],
    fallback: None,
};

/// Astro's, for a site it builds into files.
pub(crate) const ASTRO: Routes = Routes {
    headers: &[("^/assets/(.*)$", PUBLIC_IMMUTABLE), ("^/_astro/(.*)$", PUBLIC_IMMUTABLE)],
    not_found: &[],
    fallback: None,
};
