//! MCP tool annotations (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`) so clients and
//! directory reviewers can classify read vs write tools. Hints only: never a security boundary.

use serde_json::{Value, json};

use crate::Operation;
use crate::effect::Does;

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

/// Hints for a contract operation, each from what the operation says it does (`Operation::effect`). MCP has no hint for what
/// hands out a secret or lets somebody in, and a client asks a person first, if ever, for what is destructive: so all that
/// cannot be taken back says it is (decision 0213). A link good for a while changes nothing and is still not marked
/// read-only: a client may run what only reads without asking anyone.
#[must_use]
pub const fn for_operation(op: &Operation) -> Annotations {
    let effect = op.effect;
    Annotations {
        title: None,
        read_only_hint: matches!(effect.does, Does::Reads),
        destructive_hint: effect.does.for_good(),
        idempotent_hint: !effect.every_time,
        open_world_hint: effect.outside || effect.strangers,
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

#[cfg(test)]
#[path = "mcp_annotations_tests.rs"]
mod tests;
