//! MCP tool annotations (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`) so clients and
//! directory reviewers can classify read vs write tools. Hints only: never a security boundary.

use serde_json::{Value, json};

use crate::{Method, Operation};

/// The four MCP ToolAnnotations hints, plus an optional display title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Annotations {
    pub title: Option<&'static str>,
    pub read_only_hint: bool,
    pub destructive_hint: bool,
    pub idempotent_hint: bool,
    pub open_world_hint: bool,
}

impl Annotations {
    /// As the MCP `annotations` object on a tool.
    #[must_use]
    pub fn as_json(self) -> Value {
        let mut object = json!({
            "readOnlyHint": self.read_only_hint,
            "destructiveHint": self.destructive_hint,
            "idempotentHint": self.idempotent_hint,
            "openWorldHint": self.open_world_hint,
        });
        if let Some(title) = self.title
            && let Some(map) = object.as_object_mut()
        {
            map.insert("title".into(), Value::from(title));
        }
        object
    }
}

/// Hints for a contract operation: reads are closed and read-only; writes that remove or undo are destructive;
/// every write takes an idempotency key so retries are safe; most writes reach servers or GitHub (open world).
#[must_use]
pub fn for_operation(op: &Operation) -> Annotations {
    let read = op.method == Method::Get;
    Annotations {
        title: None,
        read_only_hint: read,
        destructive_hint: !read && destructive(op),
        idempotent_hint: !read,
        open_world_hint: !read && open_world(op),
    }
}

/// Closed-world, read-only hints for a keyless calculator (no Weft account state changes).
#[must_use]
pub const fn keyless_read_only() -> Annotations {
    Annotations {
        title: None,
        read_only_hint: true,
        destructive_hint: false,
        idempotent_hint: true,
        open_world_hint: false,
    }
}

fn destructive(op: &Operation) -> bool {
    let id = op.id;
    let tool = op.mcp_tool;
    [
        "remove",
        "delete",
        "revoke",
        "rollback",
        "destroy",
        "take_down",
        "halt",
        "disconnect",
        "disable",
        "deny",
        "unset",
        "block",
        "dismiss",
    ]
    .iter()
    .any(|word| id.contains(word) || tool.contains(word))
}

fn open_world(op: &Operation) -> bool {
    // Reaches GitHub, a cloud provider, a customer server, Stripe, or DNS outside Weft's own stores.
    let id = op.id;
    id.starts_with("servers.")
        || id.starts_with("clouds.")
        || id.starts_with("deployments.")
        || id.starts_with("import.")
        || id.starts_with("billing.")
        || id.starts_with("domains.")
        || id.starts_with("agents.")
        || id.starts_with("edge.")
        || id.starts_with("runs.")
        || id.contains("install")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OPERATIONS;

    #[test]
    fn every_get_is_read_only_and_closed() {
        for op in OPERATIONS.iter().filter(|op| op.method == Method::Get) {
            let hints = for_operation(op);
            assert!(hints.read_only_hint, "{}", op.id);
            assert!(!hints.destructive_hint, "{}", op.id);
            assert!(!hints.open_world_hint, "{}", op.id);
        }
    }

    #[test]
    fn rollback_and_delete_are_destructive_writes() {
        for id in ["projects.rollback", "projects.delete", "servers.destroy", "env.unset"] {
            let op = OPERATIONS.iter().find(|op| op.id == id).unwrap_or_else(|| panic!("missing {id}"));
            let hints = for_operation(op);
            assert!(!hints.read_only_hint, "{id}");
            assert!(hints.destructive_hint, "{id}");
            assert!(hints.idempotent_hint, "{id}");
        }
    }

    #[test]
    fn deploy_is_an_open_world_write() {
        let op = OPERATIONS.iter().find(|op| op.id == "deployments.create").unwrap();
        let hints = for_operation(op);
        assert!(!hints.read_only_hint);
        assert!(!hints.destructive_hint, "deploy is additive");
        assert!(hints.open_world_hint);
        assert!(hints.idempotent_hint);
    }
}
