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
