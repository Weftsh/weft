//! Values the control plane's own tests build from. They live outside `http/`, whose every change starts the
//! dashboard's gate, so that a field added to a domain type lands in a push of its own (CLAUDE.md, "Known fixes").

use weft_domain::{AccessPolicy, Project, ProjectId, ProjectSlug, RepoRef, TeamId, Timestamp};

/// `team_a`'s project `name` (`prj_<name>`), built from `acme/<name>`, with everything else as a new project has it.
pub(crate) fn project(name: &str) -> Project {
    Project {
        id: ProjectId::parse(&format!("prj_{name}")).unwrap(),
        team: TeamId::parse("team_a").unwrap(),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse(&format!("acme/{name}")).unwrap(),
        root: None,
        access: AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}
