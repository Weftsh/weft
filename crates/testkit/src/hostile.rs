//! What a program can print and a server can say, for the contract of every store that keeps such text: Postgres refuses
//! a NUL in it, and one refused line would refuse everything sent with it. A store keeps the rest as it was said.

/// Text with NULs in it, beside what must be kept as it is: a colour, an escaped NUL written out, a character of four
/// bytes.
pub const HOSTILE: &str = "\0it said \u{1b}[31mno\u{1b}[0m,\0 \\u0000 and \u{1f600}\0";

/// [`HOSTILE`] as every store gives it back.
pub const HOSTILE_KEPT: &str = "it said \u{1b}[31mno\u{1b}[0m, \\u0000 and \u{1f600}";
