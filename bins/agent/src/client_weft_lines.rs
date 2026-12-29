//! The agent's own lines, handed to the control plane (decision 0939).

use std::time::Duration;

use weft_contracts::weft_lines::{
    LinesOf, LinesTaken, WEFT_LINES_ROUTE, WeftField, WeftLine, WeftLines, WeftValue,
};
use weft_contracts::{ApiError, LinesFrom};
use weft_domain::log_line::{FieldValue, LeavingLine};

use super::{Client, JSON, json};

/// How long one batch may take, its answer included.
const WITHIN: Duration = Duration::from_secs(10);

impl Client {
    /// Hands over one batch of the lines that `release` of `of` wrote, tried once: one held back with a 429 is refused like any other, where every other call
    /// waits and is sent again (`again`). Answers from which level to go on; none where the control plane wants none.
    pub(crate) fn weft_lines(
        &self,
        of: LinesOf,
        release: &str,
        lines: impl Iterator<Item = LeavingLine>,
    ) -> Result<Option<LinesFrom>, ApiError> {
        let lines: Vec<WeftLine> = lines.map(|line| self.weft_line(&line)).collect();
        let batch = WeftLines {
            server: self.server.as_str().into(),
            program: of,
            release: release.into(),
            lines: lines.into(),
        };
        let (path, body) = (WEFT_LINES_ROUTE.1, json(&batch)?);
        let url = format!("{}{path}", self.base);
        let taken: LinesTaken = self.read(self.reach.call(|agent| {
            let request = self.signed(agent.post(&url), "POST", path, &body);
            let request = request.config().timeout_global(Some(WITHIN)).build();
            request.content_type(JSON).send(&body)
        }))?;
        Ok(taken.lines_from)
    }

    fn weft_line(&self, line: &LeavingLine) -> WeftLine {
        let field = |(name, value): &(&str, FieldValue)| WeftField {
            name: (*name).into(),
            value: match value {
                FieldValue::Text(text) => WeftValue::Text(text.as_str().into()),
                FieldValue::Whole(number) => WeftValue::Whole(*number),
                FieldValue::Fraction(number) => WeftValue::Fraction(*number),
                FieldValue::Flag(flag) => WeftValue::Flag(*flag),
            },
        };
        let fields: Vec<WeftField> = line.fields().iter().map(field).collect();
        WeftLine {
            at: self.signing.dated(line.at().as_millis()),
            level: line.level().as_str().into(),
            module: line.module().into(),
            message: line.message().into(),
            fields: fields.into(),
        }
    }
}
