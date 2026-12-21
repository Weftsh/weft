//! Changing a project's firewall (decision 0056): read from what people type, then made by the project store
//! in one step, so two people changing it at once both have their way.

use weft_domain::{FirewallChange, FirewallError, IpAction, IpNet, IpRule, Project, RateLimit, TeamId};
use weft_ports::{Clock, FirewallChanged, Ids, ProjectStore};

use crate::projects::{ProjectError, Projects};

/// How long a rate limit's window is when nobody says.
pub const DEFAULT_LIMIT_SECONDS: u64 = 60;

/// Blocks or allows `range`, as people write it.
pub fn rule(range: &str, action: IpAction) -> Result<FirewallChange, ProjectError> {
    Ok(FirewallChange::Set(IpRule { net: IpNet::parse(range)?, action }))
}

/// Takes away the rule for `range`.
pub fn removal(range: &str) -> Result<FirewallChange, ProjectError> {
    Ok(FirewallChange::Remove(IpNet::parse(range)?))
}

/// A limit of `requests` (a number, or `off`) in `per` seconds ([`DEFAULT_LIMIT_SECONDS`] when left out).
pub fn limit(requests: &str, per: Option<&str>) -> Result<FirewallChange, ProjectError> {
    let requests = requests.trim();
    if requests.eq_ignore_ascii_case("off") {
        return Ok(FirewallChange::Limit(None));
    }
    let number = |text: &str| text.trim().parse::<u64>().map_err(|_| FirewallError::Limit);
    let requests = u32::try_from(number(requests)?).map_err(|_| FirewallError::Limit)?;
    let per = per.map_or(Ok(DEFAULT_LIMIT_SECONDS), number)?;
    Ok(FirewallChange::Limit(Some(RateLimit::new(requests, per)?)))
}

/// Cloudflare in front of the project's custom domains (decision 0102), `on` or `off` as people write it.
pub fn cloudflare(state: &str) -> Result<FirewallChange, ProjectError> {
    match state.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" => Ok(FirewallChange::Cloudflare(true)),
        "off" | "false" | "no" => Ok(FirewallChange::Cloudflare(false)),
        other => Err(FirewallError::OnOrOff(other.to_owned()).into()),
    }
}

impl<S: ProjectStore, I: Ids + ?Sized, C: Clock + ?Sized> Projects<'_, S, I, C> {
    /// Makes `change` to the team's project's firewall: the project as it is now, and whether it changed.
    pub async fn change_firewall(
        &self,
        team: &TeamId,
        name: &str,
        change: FirewallChange,
    ) -> Result<(Project, bool), ProjectError> {
        let mut project = self.get(team, name).await?;
        match self.store.change_firewall(&project.id, change).await? {
            FirewallChanged::NoProject => Err(ProjectError::NotFound(name.to_owned())),
            FirewallChanged::Refused(refused) => Err(refused.into()),
            FirewallChanged::Made { firewall, changed } => {
                project.firewall = firewall;
                Ok((project, changed))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::{ManualClock, MemoryProjects, SequentialIds};
    use weft_testkit::block_on;

    use super::*;
    use crate::projects::NewProject;

    fn team() -> TeamId {
        TeamId::parse("team_a").unwrap()
    }

    #[test]
    fn reads_a_range_and_a_limit_as_people_write_them() {
        assert!(
            matches!(rule("198.51.100.7/24", IpAction::Block), Ok(FirewallChange::Set(r)) if r.net.to_string() == "198.51.100.0/24")
        );
        assert!(matches!(rule("203.0.113.7/33", IpAction::Block), Err(ProjectError::InvalidRange(_))));
        assert!(matches!(removal("shop"), Err(ProjectError::InvalidRange(_))));
        assert_eq!(limit("OFF", None), Ok(FirewallChange::Limit(None)));
        assert_eq!(cloudflare(" On "), Ok(FirewallChange::Cloudflare(true)));
        assert_eq!(cloudflare("off"), Ok(FirewallChange::Cloudflare(false)));
        assert_eq!(
            cloudflare("orange"),
            Err(ProjectError::Firewall(FirewallError::OnOrOff("orange".into())))
        );
        assert_eq!(limit("3", None), Ok(FirewallChange::Limit(RateLimit::new(3, 60).ok())));
        assert_eq!(limit(" 100 ", Some("3600")), Ok(FirewallChange::Limit(RateLimit::new(100, 3600).ok())));
        for (requests, per) in
            [("0", None), ("lots", None), ("5000000000", None), ("3", Some("0")), ("3", Some("x"))]
        {
            assert_eq!(
                limit(requests, per),
                Err(ProjectError::Firewall(FirewallError::Limit)),
                "{requests} {per:?}"
            );
        }
    }

    #[test]
    fn changes_only_the_teams_own_project_and_says_why_it_refuses() {
        let (store, ids, clock) =
            (MemoryProjects::default(), SequentialIds::default(), ManualClock::default());
        let projects = Projects { store: &store, ids: &ids, clock: &clock };
        let new = NewProject {
            name: "shop".to_owned(),
            repo: "acme/shop".to_owned(),
            root_directory: None,
            production_branch: None,
            dockerfile_path: None,
            node_version: None,
        };
        block_on(projects.create(&team(), &new)).unwrap();
        let (project, changed) = block_on(projects.change_firewall(
            &team(),
            "shop",
            rule("203.0.113.7", IpAction::Block).unwrap(),
        ))
        .unwrap();
        assert!(changed && !project.firewall.admits("203.0.113.7".parse().unwrap()));
        let theirs = TeamId::parse("team_b").unwrap();
        let refused = block_on(projects.change_firewall(&theirs, "shop", removal("203.0.113.7").unwrap()));
        assert_eq!(
            refused,
            Err(ProjectError::NotFound("shop".to_owned())),
            "another team's project is not found"
        );
        for n in 1..weft_domain::MAX_IP_RULES {
            let range = format!("10.0.{}.{}", n / 256, n % 256);
            block_on(projects.change_firewall(&team(), "shop", rule(&range, IpAction::Block).unwrap()))
                .unwrap();
        }
        let full = block_on(projects.change_firewall(
            &team(),
            "shop",
            rule("198.51.100.1", IpAction::Allow).unwrap(),
        ));
        assert_eq!(full, Err(ProjectError::Firewall(FirewallError::TooManyRules)));
    }
}
