use super::*;

#[test]
fn names_every_operation_once_on_every_surface() {
    for (i, op) in OPERATIONS.iter().enumerate() {
        for other in OPERATIONS.iter().skip(i + 1) {
            assert_ne!(op.id, other.id);
            assert_ne!(op.cli, other.cli, "{} and {} share a CLI command", op.id, other.id);
            assert_ne!(op.mcp_tool, other.mcp_tool);
            assert!(
                op.path != other.path || op.method != other.method,
                "{} and {} share a route",
                op.id,
                other.id
            );
        }
        assert!(op.path.starts_with("/v1/"), "{} is not versioned", op.id);
        // A word that is a switch (`weft logs --whole`) ends the command: it is a switch on the words before it.
        let switches = op.cli.iter().position(|word| word.starts_with("--"));
        assert!(
            switches.is_none_or(|at| at > 0 && at + 1 == op.cli.len()),
            "{}: a switch ends a command",
            op.id
        );
    }
}

#[test]
fn declares_every_path_placeholder_as_an_input() {
    for op in OPERATIONS {
        let placeholders = op.path.split('{').skip(1).filter_map(|rest| rest.split('}').next());
        for placeholder in placeholders {
            let input = op.inputs.iter().find(|i| i.name == placeholder);
            assert!(
                input.is_some_and(|i| i.required),
                "{}: {{{placeholder}}} is not a required input",
                op.id
            );
        }
        for (i, input) in op.inputs.iter().enumerate() {
            assert!(
                op.inputs.iter().skip(i + 1).all(|other| other.name != input.name),
                "{}: {} twice",
                op.id,
                input.name
            );
        }
    }
}

/// An operation on a project names it as `{name}`, which is how an agent token's reach is checked; one on the
/// team's own things is for people and the operator alone, and one on every team's servers for the operator alone.
#[test]
fn every_project_guard_names_its_project_in_the_path() {
    for op in OPERATIONS {
        let on_project = op.path.starts_with("/v1/projects/{name}");
        match op.guard {
            Guard::Anyone | Guard::Team | Guard::Operator => {}
            _ => assert!(on_project, "{} is guarded as a project's but its path names none", op.id),
        }
        if on_project {
            assert_ne!(op.guard, Guard::Team, "{} is on a project: guard it by what it touches", op.id);
            assert_ne!(op.guard, Guard::Operator, "{} is on a project: guard it by what it touches", op.id);
        }
    }
}

/// An operation on a project may name a second one beside it (`env.copy_from`), which an agent token's scope is asked
/// about too: each such input is one the contract knows for a project's name, and nothing else is.
#[test]
fn an_input_that_names_a_project_is_known_for_one() {
    for op in OPERATIONS {
        for input in op.inputs.iter().filter(|input| !(op.in_path("name") && input.name == "name")) {
            // One in the person's Vercel account is none of Weft's.
            let says = input.summary.to_lowercase().replace("the vercel project's", "");
            let names_one = ["project's name", "the one project", "the project: its address"]
                .iter()
                .any(|words| says.contains(words));
            // A project not made yet is nobody's: only a team's own operations make one.
            let makes_one = input.name == "name" && op.guard == Guard::Team;
            assert!(
                input.names_a_project() == names_one || makes_one,
                "{}: `{}` ({}) and `Input::names_a_project` do not agree",
                op.id,
                input.name,
                input.summary
            );
        }
    }
}

/// The check on a token's scope reads the one input the guard names (decision 0030). One its operation did not take
/// would read as left out whatever the handler was told, and `env.copy_from` once named its environment in a field the
/// check looked for second.
#[test]
fn a_guard_decided_by_an_input_names_one_its_operation_takes() {
    for op in OPERATIONS {
        let Some(decides) = op.guard.decided_by() else { continue };
        let input = op.inputs.iter().find(|input| input.name == decides);
        assert!(input.is_some_and(|input| !input.flag), "{} takes no value `{decides}`", op.id);
        assert_ne!(decides, "name", "{}: the project is not what decides its guard", op.id);
    }
}

/// A write that says which environment, branch, scope or deployment it is for is judged by that very input, or needs
/// production whatever it says.
#[test]
fn a_write_that_says_what_it_touches_is_guarded_by_it_or_needs_production() {
    let says = ["environment", "environments", "branch", "scope", "deployment"];
    for op in OPERATIONS.iter().filter(|op| op.path.starts_with("/v1/projects/{name}") && !op.uses_query()) {
        for input in op.inputs.iter().filter(|input| says.contains(&input.name)) {
            let decided = op.guard.decided_by() == Some(input.name);
            assert!(
                decided || op.guard == Guard::Production,
                "{} is not guarded by its `{}`",
                op.id,
                input.name
            );
        }
    }
}

/// An environment left out is one nobody chose, and previews are any branch's: a write that itself decides the value (a
/// service's address and password) reaches production alone then. `env.set` may mean both, as whoever asks gives the value.
#[test]
fn a_write_reaches_both_environments_unasked_only_with_a_value_its_caller_gave() {
    let gives_the_value = ["env.set"];
    for op in OPERATIONS.iter().filter(|op| op.method != Method::Get) {
        let environments = |input: &&Input| input.name.starts_with("environment") && !input.required;
        for input in op.inputs.iter().filter(environments) {
            let default = input.summary.split_once("(default").map(|(_, default)| default);
            let default =
                default.unwrap_or_else(|| panic!("{}: say what `{}` is left out", op.id, input.name));
            assert!(!default.contains("both") || gives_the_value.contains(&op.id), "{}: {default}", op.id);
        }
    }
}

/// An agent chooses an operation by its summary. These spoke of databases to be had while every one was refused; the day
/// a template can be provisioned, they stop saying that none can.
#[test]
fn a_marketplace_operation_that_needs_a_service_says_whether_there_can_be_one() {
    use weft_domain::marketplace::{TemplateStatus, catalog};
    let none = !catalog().iter().any(|entry| entry.status == TemplateStatus::Available);
    for id in ["provision", "link", "backup_config", "backup", "restore"] {
        let id = format!("marketplace.{id}");
        let op = OPERATIONS.iter().find(|op| op.id == id).unwrap_or_else(|| panic!("no {id}"));
        assert_eq!(op.summary.contains("Coming soon"), none, "{id}: {}", op.summary);
    }
}
