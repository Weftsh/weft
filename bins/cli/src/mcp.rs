//! `weft mcp`: every operation in the contract as an MCP tool, over stdin and stdout (JSON-RPC 2.0, one
//! message per line), for coding agents on this machine. The tools and how each becomes an API call are
//! `weft_contracts::mcp`'s, which the control plane serves over HTTP too (decision 0161), so neither surface can
//! drift from the API.

use std::io::{BufRead, Write};

use weft_contracts::mcp::Perform;

pub(crate) fn serve(
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    call: &Perform<'_>,
) -> std::io::Result<()> {
    let mut line = String::new();
    while input.read_line(&mut line)? > 0 {
        if !line.trim().is_empty()
            && let Some(response) = weft_contracts::mcp::handle(&line, call)
        {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
        line.clear();
    }
    Ok(())
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
