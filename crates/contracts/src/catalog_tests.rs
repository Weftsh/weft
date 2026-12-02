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
