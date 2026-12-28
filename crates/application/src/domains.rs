//! A project's custom domains: production answers on each, as well as on its own URL. A domain another team's project
//! holds moves to the team that proves in DNS that it is its own (decision 0182).

use weft_domain::domain_proof::{self, ProofRecord};
use weft_domain::{Activity, CustomDomain, DomainError, MOST_DOMAINS, Project};
use weft_ports::{
    Clock, DomainResolver, DomainStoreError, Mail, MessageAuth, ProjectStore, TellsOfDomains, Word,
};

/// How many times an add reads again a domain that changed hands while it was being moved.
const TRIES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainsError {
    #[error("{0}")]
    Invalid(#[from] DomainError),
    #[error("{domain} already belongs to {owner}: remove it there first")]
    Taken { domain: CustomDomain, owner: String },
    #[error(
        "{domain} belongs to a project of another team. If the domain is yours, make the record TXT {} {} at the DNS \
         provider for {}, then add it again: it moves to {project}",
        record.name,
        record.value,
        record.zone
    )]
    Unproven { domain: CustomDomain, project: String, record: Box<ProofRecord> },
    #[error(
        "{domain} belongs to a project of another team, and DNS could not be asked for the record TXT {} {} that \
         proves it is yours: {why}",
        record.name,
        record.value
    )]
    ProofUnread { domain: CustomDomain, record: Box<ProofRecord>, why: String },
    #[error(
        "{0} has {MOST_DOMAINS} domains, the most a project may have: remove one it no longer needs first"
    )]
    TooMany(String),
    #[error("{0} is private: it has no public address, so it can have no domain")]
    Private(String),
    #[error("domains are unavailable right now: {0}")]
    Unavailable(String),
}

fn unavailable(error: impl std::fmt::Display) -> DomainsError {
    DomainsError::Unavailable(error.to_string())
}

/// Why `project` could not be given a domain that is nobody else's.
fn not_kept(project: &Project, error: DomainStoreError) -> DomainsError {
    match error {
        DomainStoreError::TooMany => DomainsError::TooMany(project.name.to_string()),
        other => unavailable(other),
    }
}

/// The ports domain use cases need, and the platform's own domains, which no project may claim.
#[derive(Debug)]
pub struct Domains<'a, D, P, R, A, M: ?Sized, C: ?Sized> {
    pub domains: &'a D,
    pub projects: &'a P,
    pub platform_domains: [&'a str; 2],
    /// Asks DNS for the record that proves a domain another team holds (decision 0182); with none, nothing is asked
    /// and such a domain stays where it is.
    pub resolver: Option<R>,
    /// Signs a team's proof of a domain, under a key derived for `domain_proof::PURPOSE`.
    pub proofs: &'a M,
    /// Where the team a domain leaves is told, in the step that moves it.
    pub activity: &'a A,
    pub clock: &'a C,
}

impl<D, P, R, A, M, C> Domains<'_, D, P, R, A, M, C>
where
    D: TellsOfDomains<A>,
    P: ProjectStore,
    R: DomainResolver,
    M: MessageAuth + ?Sized,
    C: Clock + ?Sized,
{
    /// Production answers on `text` as well, unless the project is private (decision 0167): a private project has
    /// no public address to give it. A domain another project of this team holds stays there; one another team's
    /// project holds moves here once DNS holds this team's proof of it (decision 0182).
    pub async fn add(&self, project: &Project, text: &str) -> Result<CustomDomain, DomainsError> {
        let domain = CustomDomain::parse(text, &self.platform_domains)?;
        if project.access.private {
            return Err(DomainsError::Private(project.name.to_string()));
        }
        let mut proven = false;
        for _ in 0..TRIES {
            let holder = match self.domains.add(&project.id, &domain).await {
                Ok(()) => return Ok(domain),
                Err(DomainStoreError::Taken { project: holder, .. }) => holder,
                Err(error) => return Err(not_kept(project, error)),
            };
            if holder == project.id {
                return Err(DomainsError::Taken { domain, owner: project.name.to_string() });
            }
            let held_by = self.projects.by_id(&holder).await.map_err(unavailable)?;
            if let Some(ours) = held_by.as_ref().filter(|held_by| held_by.team == project.team) {
                return Err(DomainsError::Taken { domain, owner: ours.name.to_string() });
            }
            // Another team's, or a project no longer there: it moves to the team that proves the domain is its own.
            if !proven {
                self.prove(project, &domain).await?;
                proven = true;
            }
            let word = held_by.map(|held_by| self.it_left(&held_by, &domain));
            let moved = self
                .domains
                .move_to_telling(self.activity, &domain, &holder, &project.id, word.as_ref())
                .await;
            if moved.map_err(|error| not_kept(project, error))? {
                return Ok(domain);
            }
            // It changed hands since it was read (removed, or moved again): read it again.
        }
        Err(DomainsError::Unavailable(format!(
            "{domain} changed hands {TRIES} times while it was being moved here: add it again"
        )))
    }

    /// Whether DNS holds `project`'s team's proof of `domain`, at `_weft.<domain>`.
    async fn prove(&self, project: &Project, domain: &CustomDomain) -> Result<(), DomainsError> {
        let tag = self.proofs.sign(&domain_proof::message(&project.team, domain));
        let record = ProofRecord::new(domain, &tag)
            .map(Box::new)
            .ok_or_else(|| unavailable("the key that signs proofs signs too little"))?;
        let Some(resolver) = &self.resolver else {
            let why = "this control plane asks DNS nothing (custom domains are not checked)".to_owned();
            return Err(DomainsError::ProofUnread { domain: domain.clone(), record, why });
        };
        match resolver.txt(&record.host).await {
            Ok(values) if record.found_in(&values) => Ok(()),
            Ok(_) => Err(DomainsError::Unproven {
                domain: domain.clone(),
                project: project.name.to_string(),
                record,
            }),
            Err(why) => Err(DomainsError::ProofUnread { domain: domain.clone(), record, why }),
        }
    }

    /// The team whose project held `domain` is told it left, and why, never to whom.
    fn it_left(&self, held_by: &Project, domain: &CustomDomain) -> Word {
        let entry = Activity {
            team: held_by.team.clone(),
            at: self.clock.now(),
            by: "weft".to_owned(),
            what: format!("moved {domain} from {} to a project of another team", held_by.name),
            why: format!(
                "that team proved in DNS that the domain is its own: _weft.{domain} holds its proof (decision 0182)"
            ),
            done: true,
        };
        Word { entry, mail: Mail::None }
    }

    /// Whether the project had the domain.
    pub async fn remove(&self, project: &Project, text: &str) -> Result<bool, DomainsError> {
        let domain = CustomDomain::parse(text, &[])?;
        self.domains.remove(&project.id, &domain).await.map_err(unavailable)
    }

    pub async fn list(&self, project: &Project) -> Result<Vec<CustomDomain>, DomainsError> {
        self.domains.list(&project.id).await.map_err(unavailable)
    }
}

#[cfg(test)]
#[path = "domains_tests.rs"]
mod tests;
