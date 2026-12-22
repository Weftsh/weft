//! Productions the autoscaler leaves where they are (decision 0071): each with a custom domain that reaches it by
//! its server's address, which only the domain's owner can point at another server. A person's drain moves them,
//! and says which record to change.

use std::collections::BTreeMap;

use weft_domain::{CustomDomain, ProjectId, points_by_address};
use weft_ports::{DomainStore, DomainStoreError};

/// Productions custom domains pin to their server, each with those domains.
pub type Pinned = BTreeMap<ProjectId, Vec<CustomDomain>>;

/// Each of `projects` whose production is pinned, with every domain of it that reaches it by an address. `published`:
/// whether this control plane publishes Weft's names, so a domain under its zone may follow production by a CNAME
/// instead.
pub async fn pinned_productions<D: DomainStore + ?Sized>(
    domains: &D,
    projects: &[ProjectId],
    published: bool,
) -> Result<Pinned, DomainStoreError> {
    Ok(pinned_among(&domains.of_projects(projects).await?, published))
}

/// `pinned_productions`, given the projects' domains.
pub fn pinned_among(domains: &[(CustomDomain, ProjectId)], published: bool) -> Pinned {
    let mut pinned = Pinned::new();
    for (domain, project) in domains.iter().filter(|(domain, _)| points_by_address(domain, published)) {
        pinned.entry(project.clone()).or_default().push(domain.clone());
    }
    pinned
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::MemoryDomains;
    use weft_testkit::block_on;

    use super::*;

    #[test]
    fn pins_a_production_by_a_domain_that_reaches_it_by_address() {
        let domains = MemoryDomains::default();
        let (shop, blog) = (ProjectId::parse("prj_shop").unwrap(), ProjectId::parse("prj_blog").unwrap());
        let add = |project: &ProjectId, domain: &str| {
            block_on(domains.add(project, &CustomDomain::parse(domain, &[]).unwrap())).unwrap();
        };
        add(&shop, "shop.example");
        add(&shop, "acme-shop.org");
        add(&blog, "www.blog.example");
        let both = [shop, blog.clone()];
        let pinned = block_on(pinned_productions(&domains, &both, true)).unwrap();
        let shown: Vec<_> =
            pinned.iter().flat_map(|(p, d)| d.iter().map(move |d| format!("{p}: {d}"))).collect();
        assert_eq!(
            shown,
            ["prj_shop: acme-shop.org", "prj_shop: shop.example"],
            "www.blog.example follows production by a CNAME"
        );
        let unpublished = block_on(pinned_productions(&domains, &both, false)).unwrap();
        assert_eq!(unpublished.len(), 2, "with no names published, every domain is an address");
        let blogs = block_on(pinned_productions(&domains, std::slice::from_ref(&blog), false)).unwrap();
        assert_eq!(blogs.keys().collect::<Vec<_>>(), [&blog], "of the projects asked about alone");
    }
}
