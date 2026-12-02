//! What moving a project from another host does (decision 0015), decided from what was read and nothing
//! else: the Weft project, the variables for production and previews, the domains, and a line for each thing
//! that cannot carry over, with what to do instead. The control plane carries the plan out.

use weft_ports::ImportedProject;

/// One variable to set: its value, for these Weft environments (`production`, `preview`, comma-separated).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedVariable {
    pub name: String,
    pub value: String,
    pub targets: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    /// The Weft project's name.
    pub name: String,
    pub repo: Option<String>,
    pub root_directory: Option<String>,
    pub variables: Vec<PlannedVariable>,
    pub domains: Vec<String>,
    /// What is not carried over, one line each.
    pub warnings: Vec<String>,
}

/// The plan for `project`, into the Weft project `name` (the host's own name when `None`).
pub fn plan_import(project: &ImportedProject, name: Option<&str>) -> ImportPlan {
    let name = name.map_or_else(|| project.name.clone(), str::to_owned);
    let mut warnings = Vec::new();
    for (key, value) in &project.settings {
        warnings.push(format!(
            "Vercel's dashboard sets {key} to `{value}`, and Weft reads vercel.json: add \"{key}\": \"{value}\" to it"
        ));
    }
    let mut variables = Vec::new();
    for variable in &project.variables {
        let targets: Vec<&str> = ["production", "preview"]
            .into_iter()
            .filter(|t| variable.targets.iter().any(|v| v.eq_ignore_ascii_case(t)))
            .collect();
        match (&variable.value, targets.is_empty()) {
            (_, true) => warnings.push(format!(
                "{}: set for development only on Vercel, so left out (`weft env pull` gives local runs a project's values)",
                variable.name
            )),
            (None, false) => warnings.push(format!(
                "{}: Vercel keeps it sensitive and will not show its value: set it with `weft env set {name} {}`",
                variable.name, variable.name
            )),
            (Some(value), false) => variables.push(PlannedVariable {
                name: variable.name.clone(),
                value: value.clone(),
                targets: targets.join(","),
            }),
        }
    }
    let mut domains = Vec::new();
    for domain in &project.domains {
        if domain.ends_with(".vercel.app") {
            warnings.push(format!(
                "{domain}: a Vercel address, left behind: the project gets a Weft URL of its own"
            ));
        } else {
            domains.push(domain.clone());
        }
    }
    for domain in &project.branch_domains {
        warnings.push(format!(
            "{domain}: Vercel serves one branch there, and Weft serves production on custom domains: left out"
        ));
    }
    ImportPlan {
        name,
        repo: project.repo.clone(),
        root_directory: project.root_directory.clone(),
        variables,
        domains,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use weft_ports::ImportedVariable;

    use super::*;

    fn variable(name: &str, value: Option<&str>, targets: &[&str]) -> ImportedVariable {
        ImportedVariable {
            name: name.to_owned(),
            value: value.map(str::to_owned),
            targets: targets.iter().map(|t| (*t).to_owned()).collect(),
        }
    }

    fn storefront() -> ImportedProject {
        ImportedProject {
            name: "storefront".to_owned(),
            repo: Some("acme/storefront".to_owned()),
            root_directory: Some("apps/web".to_owned()),
            settings: vec![("buildCommand".to_owned(), "pnpm build:web".to_owned())],
            variables: vec![
                variable("DATABASE_URL", Some("postgres://db"), &["production"]),
                variable("API_URL", Some("https://staging"), &["preview", "development"]),
                variable("EVERYWHERE", Some("1"), &["production", "preview", "development"]),
                variable("STRIPE_KEY", None, &["production", "preview"]),
                variable("LOCAL_ONLY", Some("x"), &["development"]),
            ],
            domains: vec!["storefront.com".to_owned(), "storefront.vercel.app".to_owned()],
            branch_domains: vec!["staging.storefront.com".to_owned()],
        }
    }

    #[test]
    fn copies_variables_for_production_and_previews() {
        let plan = plan_import(&storefront(), None);
        let set: Vec<(&str, &str)> =
            plan.variables.iter().map(|v| (v.name.as_str(), v.targets.as_str())).collect();
        assert_eq!(
            set,
            [("DATABASE_URL", "production"), ("API_URL", "preview"), ("EVERYWHERE", "production,preview")]
        );
        assert_eq!(plan.name, "storefront");
        assert_eq!(plan.root_directory.as_deref(), Some("apps/web"));
    }

    #[test]
    fn names_everything_it_leaves_out_with_what_to_do() {
        let plan = plan_import(&storefront(), Some("shop"));
        assert_eq!(plan.name, "shop");
        let said = plan.warnings.join("\n");
        for expected in [
            "add \"buildCommand\": \"pnpm build:web\" to it",
            "STRIPE_KEY: Vercel keeps it sensitive and will not show its value: set it with `weft env set shop STRIPE_KEY`",
            "LOCAL_ONLY: set for development only",
            "storefront.vercel.app: a Vercel address",
            "staging.storefront.com: Vercel serves one branch there",
        ] {
            assert!(said.contains(expected), "missing {expected:?} in:\n{said}");
        }
        assert_eq!(plan.domains, ["storefront.com"]);
    }
}
