//! Which of a project's variables `weft dev` gives to programs on a person's own machine (decision 0033).
//!
//! In a deploy, whatever a variable says is said inside the app's container. On a person's machine it is said as them,
//! beside their keys and their own Weft token, and some names speak to the shell, the runtime or the package manager
//! before the app starts: `NODE_OPTIONS` and `BASH_ENV` name code to run, `npm_config_registry` where to fetch it from.
//! Whoever may set a preview's variables, an agent's token held to previews included (decision 0030), would run what
//! they like there. So those names stay out unless the person lets one through, and the app still gets the rest.
//!
//! The list is of what common shells, runtimes, package managers and build tools document that they read for themselves.
//! A name only the app reads is the app's own, whatever the app does with it.

use std::collections::BTreeMap;

/// Names that steer a program and not the app, in capitals: some are read in any case (`https_proxy`).
const NAMES: &[&str] = &[
    // Shells and what every program inherits.
    "BASHOPTS",
    "BASH_ENV",
    "CDPATH",
    "COMSPEC",
    "GLOBIGNORE",
    "HOME",
    "IFS",
    "PATH",
    "PROMPT_COMMAND",
    "PS4",
    "SHELL",
    "SHELLOPTS",
    "TMPDIR",
    "ZDOTDIR",
    // The C library, and what it loads.
    "GCONV_PATH",
    "GLIBC_TUNABLES",
    "HOSTALIASES",
    "LOCALDOMAIN",
    "LOCPATH",
    "MALLOC_TRACE",
    "NLSPATH",
    "RESOLV_HOST_CONF",
    "RES_OPTIONS",
    // Whom programs trust and where their traffic goes.
    "ALL_PROXY",
    "CURL_CA_BUNDLE",
    "CURL_HOME",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NETRC",
    "NO_PROXY",
    "OPENSSL_CONF",
    "OPENSSL_CONF_INCLUDE",
    "OPENSSL_ENGINES",
    "OPENSSL_MODULES",
    "REQUESTS_CA_BUNDLE",
    "SSH_ASKPASS",
    "SSH_AUTH_SOCK",
    "SSLKEYLOGFILE",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    "SUDO_ASKPASS",
    "WGETRC",
    // Programs other programs start.
    "BROWSER",
    "BROWSER_ARGS",
    "EDITOR",
    "LAUNCH_EDITOR",
    "LESSCLOSE",
    "LESSOPEN",
    "MANPAGER",
    "PAGER",
    "REACT_EDITOR",
    "VISUAL",
    // Node and what starts it. `NODE_ENV` and other names an app makes up stay.
    "ESBUILD_BINARY_PATH",
    "NAPI_RS_NATIVE_LIBRARY_PATH",
    "NODE_COMPILE_CACHE",
    "NODE_EXTRA_CA_CERTS",
    "NODE_OPTIONS",
    "NODE_PATH",
    "NODE_REDIRECT_WARNINGS",
    "NODE_REPL_EXTERNAL_MODULE",
    "NODE_REPL_HISTORY",
    "NODE_TLS_REJECT_UNAUTHORIZED",
    "NODE_V8_COVERAGE",
    "NPM_EXECPATH",
    "NPM_NODE_EXECPATH",
    "PRISMA_BINARIES_MIRROR",
    "PRISMA_ENGINES_MIRROR",
    "PRISMA_MIGRATION_ENGINE_BINARY",
    "PRISMA_QUERY_ENGINE_BINARY",
    "PRISMA_QUERY_ENGINE_LIBRARY",
    "PRISMA_SCHEMA_ENGINE_BINARY",
    "SASS_BINARY_PATH",
    "SWC_BINARY_PATH",
    // Ruby, PHP, Java, Erlang and .NET.
    "ASPNETCORE_HOSTINGSTARTUPASSEMBLIES",
    "CLASSPATH",
    "COR_ENABLE_PROFILING",
    "COR_PROFILER",
    "COR_PROFILER_PATH",
    "ELIXIR_ERL_OPTIONS",
    "GEM_HOME",
    "GEM_PATH",
    "JAVA_HOME",
    "JAVA_OPTS",
    "JAVA_TOOL_OPTIONS",
    "JDK_JAVA_OPTIONS",
    "PHPRC",
    "PHP_INI_SCAN_DIR",
    "RUBYLIB",
    "RUBYOPT",
    "RUBYSHELL",
    "_JAVA_OPTIONS",
    // Go, Rust, C and make.
    "CC",
    "CXX",
    "GNUMAKEFLAGS",
    "GOENV",
    "GOFLAGS",
    "GOPATH",
    "GOPROXY",
    "GOROOT",
    "GOTOOLCHAIN",
    "MAKEFILES",
    "MAKEFLAGS",
    "PKG_CONFIG",
    "RUSTDOC",
    "RUSTFLAGS",
];

/// Beginnings that are one program's own, in capitals. The loader's (`ld.so`) are each spelled out, as LaunchDarkly's
/// names start with `LD_` too. No variable may start with `WEFT_` (`EnvName`): it is here as well, since a `weft` that
/// the dev script starts sends the person's token to where `WEFT_API_URL` says.
const BEGINNINGS: &[&str] = &[
    "BUNDLE_",
    "BUN_",
    "CARGO_",
    "CGO_",
    "COMPOSER_",
    "COMPOSE_",
    "CORECLR_",
    "COREPACK_",
    "DENO_",
    "DOCKER_",
    "DOTNET_",
    "DYLD_",
    "ERL_",
    "GIT_",
    "GRADLE_",
    "LD_ASSUME_",
    "LD_AUDIT",
    "LD_BIND_",
    "LD_DEBUG",
    "LD_DYNAMIC_",
    "LD_HWCAP",
    "LD_LIBRARY_PATH",
    "LD_ORIGIN_PATH",
    "LD_PRELOAD",
    "LD_PROFILE",
    "LD_SHOW_",
    "LD_TRACE_",
    "LD_USE_",
    "LUA_",
    "MAVEN_",
    "NPM_CONFIG_",
    "NX_",
    "PERL",
    "PIPENV_",
    "PIP_",
    "PNPM_CONFIG_",
    "POETRY_",
    "PYTHON",
    "RUSTC",
    "RUSTUP_",
    "TS_NODE_",
    "TURBO_",
    "UV_",
    "WEFT_",
    "XDEBUG_",
    "XDG_",
    "YARN_",
];

/// What starts as one of those and is an app's all the same: names apps are commonly given that steer nothing, and the
/// beginnings of what Nx and Bun put in a page.
const APPS_OWN: &[&str] = &[
    "DOTNET_ENVIRONMENT",
    "GIT_BRANCH",
    "GIT_COMMIT",
    "GIT_COMMIT_SHA",
    "GIT_REVISION",
    "GIT_SHA",
    "GIT_TAG",
    "PYTHONDONTWRITEBYTECODE",
    "PYTHONHASHSEED",
    "PYTHONIOENCODING",
    "PYTHONUNBUFFERED",
    "PYTHONUTF8",
    "PYTHON_ENV",
    "UV_THREADPOOL_SIZE",
];
const IN_A_PAGE: &[&str] = &["BUN_PUBLIC_", "NX_PUBLIC_"];

/// Whether a variable speaks to the programs that start an app, before the app does.
fn steers(name: &str, value: &str) -> bool {
    let name = name.to_ascii_uppercase();
    // Many apps are told where they run by `ENV=preview`, and some how a model answers by `TEMP=0.7`. A shell reads the
    // one for a file to run, and programs the other for the folder they keep files in: a word is neither.
    if matches!(name.as_str(), "ENV" | "TEMP" | "TMP") {
        return value.contains(['/', '\\', '$', '`']);
    }
    let starts_as_one_of =
        |beginnings: &[&str]| beginnings.iter().any(|beginning| name.starts_with(beginning));
    if APPS_OWN.contains(&name.as_str()) || starts_as_one_of(IN_A_PAGE) {
        return false;
    }
    NAMES.contains(&name.as_str()) || starts_as_one_of(BEGINNINGS)
}

/// A project's variables, cleared for the machine of the person who runs `weft dev`: what a program there may be given.
/// There is no other way to make one, so nothing starts a program with a project's variables as they came.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct LocalEnv {
    given: BTreeMap<String, String>,
    left_out: Vec<String>,
}

impl LocalEnv {
    /// `values` without those that steer programs, but for the names the person lets through.
    pub fn cleared(values: BTreeMap<String, String>, let_through: &[String]) -> Self {
        let mut cleared = Self::default();
        for (name, value) in values {
            if steers(&name, &value) && !let_through.contains(&name) {
                cleared.left_out.push(name);
            } else {
                cleared.given.insert(name, value);
            }
        }
        cleared
    }

    /// What the app is given.
    pub fn given(&self) -> &BTreeMap<String, String> {
        &self.given
    }

    /// The names left out, in order.
    pub fn left_out(&self) -> &[String] {
        &self.left_out
    }
}

/// Names alone: the values are secrets.
impl std::fmt::Debug for LocalEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&String> = self.given.keys().collect();
        f.debug_struct("LocalEnv").field("given", &names).field("left_out", &self.left_out).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleared(values: &[(&str, &str)], let_through: &[&str]) -> LocalEnv {
        let values = values.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
        LocalEnv::cleared(values, &let_through.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>())
    }

    fn passes(name: &str, value: &str) -> bool {
        cleared(&[(name, value)], &[]).given().contains_key(name)
    }

    #[test]
    fn leaves_out_what_steers_the_programs_that_start_an_app() {
        for name in [
            "NODE_OPTIONS",
            "NODE_PATH",
            "BASH_ENV",
            "LD_PRELOAD",
            "DYLD_INSERT_LIBRARIES",
            "PATH",
            "npm_config_script_shell",
            "NPM_CONFIG_REGISTRY",
            "BUN_OPTIONS",
            "PYTHONPATH",
            "PYTHONSTARTUP",
            "PERL5OPT",
            "RUBYOPT",
            "JAVA_TOOL_OPTIONS",
            "GIT_SSH_COMMAND",
            "TURBO_API",
            "https_proxy",
            "BROWSER",
            "WEFT_API_URL",
            "XDEBUG_CONFIG",
            "XDEBUG_MODE",
            "COMSPEC",
            "LOCALDOMAIN",
            "RES_OPTIONS",
            "TMPDIR",
        ] {
            let left = cleared(&[(name, "x"), ("API_URL", "y")], &[]);
            assert_eq!(left.left_out(), [name]);
            assert_eq!(left.given().keys().collect::<Vec<_>>(), ["API_URL"]);
        }
    }

    #[test]
    fn gives_the_app_what_apps_are_given() {
        for name in [
            "DATABASE_URL",
            "NODE_ENV",
            "NODE_URL",
            "NEXT_PUBLIC_API_URL",
            "VITE_API",
            "NPM_TOKEN",
            "PYTHONUNBUFFERED",
            "GIT_SHA",
            "GITHUB_TOKEN",
            "SSH_HOST",
            "BASH",
            "HOMEPAGE",
            "PATHS",
            "RUST_LOG",
            "GOOGLE_API_KEY",
            "LD_SDK_KEY",
            "PRISMA_DATABASE_URL",
            "NX_PUBLIC_API_URL",
            "UV_THREADPOOL_SIZE",
        ] {
            assert!(passes(name, "x"), "{name}");
        }
    }

    #[test]
    fn gives_env_where_it_is_a_word_and_not_where_a_shell_would_run_a_file_by_it() {
        assert!(passes("ENV", "preview"));
        for file in ["/tmp/x", "./x", "$(touch x)", "`x`"] {
            assert!(!passes("ENV", file), "{file}");
        }
    }

    #[test]
    fn gives_temp_where_it_is_a_word_and_not_where_it_names_a_folder() {
        for name in ["TEMP", "TMP"] {
            assert!(passes(name, "0.7"), "{name}");
            assert!(!passes(name, "/srv/theirs"), "{name}");
            assert!(!passes(name, r"\\theirs.example\share"), "{name}");
        }
    }

    #[test]
    fn lets_through_the_names_a_person_asks_for_and_shows_no_value() {
        let let_one = cleared(&[("NODE_OPTIONS", "--inspect=s3cret"), ("BASH_ENV", "x")], &["NODE_OPTIONS"]);
        assert_eq!(let_one.given().get("NODE_OPTIONS").map(String::as_str), Some("--inspect=s3cret"));
        assert_eq!(let_one.left_out(), ["BASH_ENV"]);
        assert!(!format!("{let_one:?}").contains("s3cret"));
    }
}
