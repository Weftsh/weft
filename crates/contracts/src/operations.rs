//! What an operation is: its method, path, CLI words, MCP tool and inputs. Every one is listed once in
//! `catalog::OPERATIONS`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

/// One input an operation takes: a `{placeholder}` in its path, or else a field of its JSON body (`POST`,
/// `PUT`) or a query parameter (`GET`, `DELETE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub name: &'static str,
    pub summary: &'static str,
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operation {
    /// Stable name: `projects.create`.
    pub id: &'static str,
    pub method: Method,
    /// Path with `{param}` placeholders: `/v1/projects/{name}`.
    pub path: &'static str,
    /// The CLI command's words after `weft`: `["projects", "create"]`.
    pub cli: &'static [&'static str],
    /// The MCP tool's name: `create_project`.
    pub mcp_tool: &'static str,
    /// One line for help text, docs and tool descriptions.
    pub summary: &'static str,
    /// What it takes. Inputs named in the path fill it; the rest form the JSON body.
    pub inputs: &'static [Input],
}

impl Operation {
    /// Whether `input` fills a `{placeholder}` in the path (rather than a body field or query parameter).
    pub fn in_path(&self, input: &str) -> bool {
        self.path.contains(&format!("{{{input}}}"))
    }

    /// Whether inputs outside the path go in the query string, as for `GET` and `DELETE`, which have no body.
    pub const fn uses_query(&self) -> bool {
        matches!(self.method, Method::Get | Method::Delete)
    }
}
