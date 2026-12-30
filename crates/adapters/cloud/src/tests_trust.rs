//! Whose word each provider's client takes for its certificate (decision 2228): Mozilla's authorities', and where those
//! refuse it, those in the file the operator named.

use std::path::PathBuf;

use weft_testkit::own_authority::OwnAuthority;

use super::*;

/// What each provider answers every call here with: a list of no servers, by each one's name for them.
const NONE: &str = r#"{"servers":[],"droplets":[],"instances":[]}"#;

/// The servers listed and one removed by `provider`: what each came to.
async fn asks(provider: impl ComputeProvider) -> [Result<(), ProviderError>; 2] {
    let listed = provider.list("the-teams-token", "weft").await.map(drop);
    [listed, provider.destroy("the-teams-token", &MachineId::parse("7").unwrap()).await]
}

/// The same of each provider at `url`, by a client that goes by the authorities in `file`.
async fn each(url: &str, file: Option<PathBuf>) -> [(&'static str, [Result<(), ProviderError>; 2]); 3] {
    let trust = Trust::new(file);
    [
        ("DigitalOcean", asks(DigitalOcean::at(url, &trust)).await),
        ("Hetzner", asks(Hetzner::at(url, &trust)).await),
        ("Vultr", asks(Vultr::at(url, &trust)).await),
    ]
}

#[test]
fn each_provider_answers_by_the_authority_the_operator_named() {
    run(async {
        let vendor = OwnAuthority::start(|_| (200, NONE));
        for (provider, came_to) in each(&vendor.url, Some(vendor.file())).await {
            assert!(came_to.iter().all(Result::is_ok), "{provider}: {came_to:?}");
        }
        let reached = vendor.reached();
        let removals: Vec<_> = reached.iter().filter(|call| call.starts_with("DELETE ")).collect();
        assert_eq!(removals, ["DELETE /v2/droplets/7", "DELETE /v1/servers/7", "DELETE /v2/instances/7"]);
        assert_eq!(reached.len(), 6, "each call arrived once: {reached:?}");
    });
}

#[test]
fn each_provider_is_refused_without_that_authority_and_hears_nothing() {
    run(async {
        let (vendor, another) = (OwnAuthority::start(|_| (200, NONE)), OwnAuthority::start(|_| (200, NONE)));
        let missing = another.file().with_file_name("missing.pem");
        for file in [None, Some(another.file()), Some(missing)] {
            let names = file.as_ref().map(|file| file.display().to_string()).unwrap_or_default();
            for (provider, came_to) in each(&vendor.url, file).await {
                for refused in came_to {
                    let Err(ProviderError::Unavailable(why)) = refused else {
                        panic!("{provider}: {refused:?}")
                    };
                    assert!(why.contains("UnknownIssuer") && why.contains(&names), "{provider}: {why}");
                }
            }
        }
        assert_eq!(vendor.reached(), [""; 0]);
    });
}
