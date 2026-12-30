//! What a person types is kept as text and read back from it: by the stores, the routing table, a job. A value `parse`
//! accepts and cannot read from its own text is a row nobody can read again. So every type with a `parse` is held here:
//! whatever it accepts reads back equal from the text it is kept as.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use proptest::prelude::*;

use crate::abuse::{ReportReason, ReportState, Reporter, TakenDownBy};
use crate::allowance::Added;
use crate::billing::StripeObject;
use crate::edge_asked::Giving;
use crate::log_line::Level;
use crate::marketplace::{MarketplaceName, ServiceStatus, Sha256Hex, TemplateId};
use crate::network::NetworkName;
use crate::oauth::{LoopbackRedirect, Redirect};
use crate::*;

/// Reads `typed` and, where it is accepted, holds what is kept of it to reading back equal; whether it was accepted.
type Holds = fn(&str) -> bool;

/// `value` from what was typed, and `again` from the text it is kept as.
fn back<T: PartialEq + Debug>(
    value: Option<T>,
    text: fn(&T) -> String,
    again: fn(&str) -> Option<T>,
) -> bool {
    let Some(value) = value else { return false };
    let kept = text(&value);
    assert_eq!(again(&kept).as_ref(), Some(&value), "kept as {kept:?}, which does not read back");
    true
}

/// What `kept` lists: a type, how it is read, how it is kept, and some of what it accepts.
type Kept = BTreeMap<&'static str, (Holds, &'static [&'static str])>;

macro_rules! kept {
    ($($type:ident by $parse:expr, $text:expr, $seeds:expr;)+) => {
        BTreeMap::from([$((
            stringify!($type),
            ((|typed: &str| back::<$type>($parse(typed), $text, $parse)) as Holds, $seeds as &[&str]),
        )),+])
    };
}

/// Every type read from text, with some of what it accepts; the words of one that is a list of them come from its source.
/// One kept in several columns is read from them joined by `|`.
fn kept() -> Kept {
    let mut all = typed_by_people();
    all.extend(lists_of_words_and_webhooks());
    all
}

fn typed_by_people() -> Kept {
    kept! {
        TeamId by |t| TeamId::parse(t).ok(), |v| v.to_string(), &["team_a", "team_gh_mona-lisa"];
        RootDirectory by |t| RootDirectory::parse(t).ok().flatten(), |v| v.to_string(), &["web/site", "a/..b", "a b/c"];
        DeployPaths by |t| DeployPaths::parse(t).ok(), |v| v.to_string(), &["web, !**/*.md", "! a /,b c", "a/[b]"];
        OutputDirectory by |t| OutputDirectory::parse(t).ok(), |v| v.to_string(), &["./dist/", "src/../a b", "/"];
        RepoRef by |t| RepoRef::parse(t).ok(), |v| v.to_string(), &["acme/shop", "Acme-Co/Shop.Web_2"];
        ProjectSlug by |t| ProjectSlug::parse(t).ok(), |v| v.to_string(), &["shop", "my-app"];
        ServerLabel by |t| ServerLabel::parse(t).ok(), |v| v.as_str().to_owned(), &["prod", "build"];
        NetworkName by |t| NetworkName::parse(t).ok(), |v| v.to_string(), &["shop", "back-office"];
        GitHubLogin by |t| GitHubLogin::parse(t).ok(), |v| v.to_string(), &["octocat", "Mona-Lisa"];
        Grantee by |t| Grantee::parse(t).ok(), |v| v.to_string(),
            &["team-members", "share-links", "org:acme", "team:Acme/web_1", "user:@Octocat"];
        EmailAddress by |t| EmailAddress::parse(t).ok(), |v| v.to_string(), &["ann@example.com", "A+b@x.Example"];
        CustomDomain by |t| CustomDomain::parse(t, &["weft.sh"]).ok(), |v| v.to_string(),
            &["www.Example.com.", "a-1.shop.example"];
        LoopbackRedirect by |t| LoopbackRedirect::parse(t).ok(), |v| v.as_str().to_owned(),
            &["http://127.0.0.1:53682/callback"];
        Redirect by Redirect::parse, |v| v.as_str().to_owned(),
            &["http://localhost:3118/oauth/callback", "https://claude.ai/api/mcp/auth_callback"];
        BucketPlace by |t| {
            let [endpoint, region, bucket, prefix] = parts(t)?;
            BucketPlace::parse(endpoint, region, bucket, Some(prefix)).ok()
        }, |v| format!("{}|{}|{}|{}", v.endpoint, v.region, v.bucket, v.prefix),
            &["https://S3.example.com:9000/|auto|acme|/weft/", "http://minio|EU-1|a.b|"];
        SshTarget by |t| {
            let [host, user, port] = parts(t)?;
            SshTarget::parse(host, Some(user), Some(port)).ok()
        }, |v| format!("{}|{}|{}", v.host, v.user, v.port),
            &["203.0.113.7|root|22", "[2001:DB8::1]|_deploy|", "Box.Example|ubuntu|022"];
        IpNet by |t| IpNet::parse(t).ok(), |v| v.to_string(),
            &["203.0.113.7", "198.51.100.7/24", "::ffff:203.0.113.7", "::ffff:203.0.113.7/16", "2001:DB8::1/32", "::/0"];
        EnvName by |t| EnvName::parse(t).ok(), |v| v.to_string(), &["DATABASE_URL", "_a1"];
        EnvTarget by |t| EnvTarget::parse(t).ok(), |v| v.to_string(), &[];
        FreezeAfter by |t| FreezeAfter::parse(t).ok(), |v| v.to_string(), &["default", "never", "007", "+15"];
        MemoryFigure by |t| MemoryFigure::parse(t).ok(), |v| v.to_string(), &["default", "128", " 0512 ", "65536"];
        RunCommand by |t| RunCommand::parse(t).ok(), |v| v.to_string(), &["npm run migrate", " ls\n"];
        LocalPath by LocalPath::parse, |v| v.as_str().to_owned(), &["/project/?name=shop&tab=env"];
        MachineId by |t| MachineId::parse(t).ok(), |v| v.to_string(), &["48261037", "m-srv_1"];
        JobPath by |t| JobPath::parse(t).ok(), |v| v.as_str().to_owned(), &["/api/email?to=ann", "/"];
        BlobPath by |t| BlobPath::parse(t).ok(), |v| v.to_string(), &["avatars/ada.png", "a=b"];
        ObjectKey by |t| ObjectKey::parse(t).ok(), |v| v.to_string(), &["blobs/prj_1/ada.png", "uploads/a"];
        ScreenshotToken by |t| ScreenshotToken::parse(t).ok(), |v| v.as_str().to_owned(),
            &["0123456789abcdef0123456789abcdef"];
        PreviewLabel by PreviewLabel::parse, |v| v.to_string(), &["feature-x--shop-abcd2345"];
        ProductionLabel by ProductionLabel::parse, |v| v.to_string(), &["shop-abcd2345"];
        CronSchedule by |t| CronSchedule::parse(t).ok(), |v| v.to_string(), &["*/5  0-6 1,15 * 7", " 0 3 * * * "];
        Version by Version::parse, |v| v.to_string(), &["22.11.0", "v022.1.0"];
        Range by |t| Range::parse(t).ok(), |v| v.to_string(), &[">=20 <23", " 1.2 - 2 || ^3.1", "22.x"];
        CloudKind by |t| CloudKind::parse(t).ok(), |v| v.as_str().to_owned(), &[];
        Reach by |t| Reach::parse(t).ok(), |v| v.to_string(), &[];
    }
}

fn lists_of_words_and_webhooks() -> Kept {
    kept! {
        TokenScope by TokenScope::parse, |v| v.as_str().to_owned(), &[];
        IpAction by IpAction::parse, |v| v.as_str().to_owned(), &[];
        Added by Added::parse, |v| v.as_str().to_owned(), &[];
        Level by Level::parse, |v| v.as_str().to_owned(), &[];
        ReportReason by ReportReason::parse, |v| v.as_str().to_owned(), &[];
        Reporter by Reporter::parse, |v| v.as_str().to_owned(), &[];
        ReportState by ReportState::parse, |v| v.as_str().to_owned(), &[];
        TakenDownBy by TakenDownBy::parse, |v| v.as_str().to_owned(), &[];
        Stage by Stage::parse, |v| v.as_str().to_owned(), &[];
        Health by Health::parse, |v| v.as_str().to_owned(), &[];
        Awake by Awake::parse, |v| v.as_str().to_owned(), &[];
        ScalingMode by ScalingMode::parse, |v| v.as_str().to_owned(), &[];
        MovePhase by MovePhase::parse, |v| v.as_str().to_owned(), &[];
        MoveCause by MoveCause::parse, |v| v.as_str().to_owned(), &[];
        Giving by Giving::parse, |v| v.as_str().to_owned(), &[];
        SpreadPhase by SpreadPhase::parse, |v| v.as_str().to_owned(), &[];
        Arch by Arch::parse, |v| v.as_str().to_owned(), &["x86_64", "aarch64"];
        Standing by Standing::parse, |v| v.as_str().to_owned(), &[];
        PlanStanding by PlanStanding::parse, |v| v.as_str().to_owned(), &[];
        StripeObject by StripeObject::parse, |v| v.as_str().to_owned(), &[];
        ReferralStanding by ReferralStanding::parse, |v| v.as_str().to_owned(), &[];
        MarketplaceName by |t| MarketplaceName::parse(t).ok(), |v| v.to_string(), &["shop-db"];
        TemplateId by |t| TemplateId::parse(t).ok(), |v| v.to_string(), &["neon"];
        ServiceStatus by ServiceStatus::parse, |v| v.as_str().to_owned(), &[];
        Sha256Hex by Sha256Hex::parse, |v| v.as_str().to_owned(), &["0a1b2c3d0a1b2c3d0a1b2c3d0a1b2c3d0a1b2c3d0a1b2c3d0a1b2c3d0a1b2c3d"];
        UploadPlace by UploadPlace::parse, |v| v.name().to_owned(), &[];
        HygieneStanding by HygieneStanding::parse, |v| v.as_str().to_owned(), &[];
        UnattendedStanding by UnattendedStanding::parse, |v| v.as_str().to_owned(), &[];
        RequestHost by RequestHost::parse, |v| v.to_string(), &["Shop.weft.app:8080", "a_b.example:", "[::1]:80"];
        WebhookUrl by |t| WebhookUrl::parse(t).ok(), |v| v.to_url(),
            &["https://Hooks.example.com/weft?a=b#c", "HTTPS://[2606:4700:4700::1111]:8443"];
        WebhookEndpointId by |t| WebhookEndpointId::parse(t).ok(), |v| v.to_string(), &["whook_1"];
        WebhookEventType by WebhookEventType::parse, |v| v.as_str().to_owned(), &[];
        WebhookDeliveryStatus by WebhookDeliveryStatus::parse, |v| v.as_str().to_owned(), &[];
    }
}

/// `text`'s `N` parts between `|`.
fn parts<const N: usize>(text: &str) -> Option<[&str; N]> {
    text.split('|').collect::<Vec<_>>().try_into().ok()
}

/// Types with a `parse` whose value is never kept as text, and why.
const NEVER_KEPT: [(&str, &str); 4] = [
    ("DiskFloor", "a server's own setting, read as its agent starts"),
    ("RemoteUrl", "one request's image address"),
    ("PathPattern", "made from the text of a rule, which is what is kept"),
    (
        "NodeAsk",
        "kept as the text the project typed (`ProjectBuild::node_version`), which `NodeAsk` read first",
    ),
];

/// Each type of this crate with a `parse`, with the words it is kept as where it is a list of them, as its source has it.
fn in_the_source() -> BTreeMap<String, Vec<String>> {
    let mut found = BTreeMap::new();
    let mut paths = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
    while let Some(path) = paths.pop() {
        if path.is_dir() {
            paths.extend(std::fs::read_dir(path).unwrap().map(|entry| entry.unwrap().path()));
            continue;
        }
        let text = std::fs::read_to_string(path).unwrap();
        let blocks = ["\nimpl ", "\n        impl "].map(|opens| text.split(opens).skip(1));
        for block in blocks.into_iter().flatten() {
            let Some((name, body)) = block.split_once(" {\n") else { continue };
            let body = body.split("\n}\n").next().unwrap();
            if !body.contains("pub fn parse(") {
                continue;
            }
            let written = ["fn as_str(self)", "fn name(self)"].iter().find_map(|kept| body.split_once(kept));
            let arms = written.map_or("", |(_, rest)| rest.split("\n    }\n").next().unwrap());
            let words = arms.split("=> \"").skip(1).map(|arm| arm.split('"').next().unwrap().to_owned());
            // Every id is one macro's: `TeamId` stands for them.
            found.insert(name.replace("$name", "TeamId"), words.collect());
        }
    }
    found
}

#[test]
fn every_type_read_from_text_is_held_here_and_so_is_every_word_it_is_kept_as() {
    let (kept, source) = (kept(), in_the_source());
    let held: BTreeSet<&str> = kept.keys().copied().chain(NEVER_KEPT.map(|(name, _)| name)).collect();
    let found: BTreeSet<&str> = source.keys().map(String::as_str).collect();
    assert_eq!(found, held, "a type with a `parse` (left) goes in `kept`, or in `NEVER_KEPT` with why");
    let mut refused = Vec::new();
    for (name, (holds, seeds)) in &kept {
        let words = &source[*name];
        assert!(!words.is_empty() || !seeds.is_empty(), "{name} is held to nothing: give it a seed");
        let all = words.iter().map(String::as_str).chain(seeds.iter().copied());
        refused.extend(all.filter(|word| !holds(word)).map(|word| format!("{name} {word:?}")));
    }
    assert!(refused.is_empty(), "words these types keep, or seeds here, that they do not read: {refused:?}");
}

/// What people put around and inside a name by accident, or on purpose.
const NOISE: [&str; 18] =
    [" ", "/", " /", "/ ", ".", "..", "-", ":", "@", "0", "a", "A", "|", "\t", "\u{a0}", "[", "]", "%"];

#[test]
fn whatever_is_accepted_of_four_characters_reads_back_as_it_is_kept() {
    let kept = kept();
    let mut texts = vec![String::new()];
    for length in 0..4 {
        let longest: Vec<String> = texts.iter().filter(|text| text.len() == length).cloned().collect();
        texts.extend(longest.iter().flat_map(|text| " /.-:0aA".chars().map(move |c| format!("{text}{c}"))));
    }
    for text in &texts {
        for (holds, _) in kept.values() {
            holds(text);
        }
    }
}

proptest! {
    #[test]
    fn whatever_is_accepted_reads_back_as_it_is_kept(
        // Twice as often at one of the ends as anywhere: that is where people leave it, and what a parser trims.
        noise in proptest::collection::vec((0..3_usize, any::<proptest::sample::Index>(), 0..NOISE.len()), 1..5),
    ) {
        for (holds, seeds) in kept().values() {
            for seed in seeds.iter() {
                let mut typed: Vec<char> = seed.chars().collect();
                for (place, anywhere, which) in &noise {
                    let at = [0, typed.len(), anywhere.index(typed.len() + 1)][*place];
                    typed.splice(at..at, NOISE[*which].chars());
                }
                holds(&typed.into_iter().collect::<String>());
            }
        }
    }
}
