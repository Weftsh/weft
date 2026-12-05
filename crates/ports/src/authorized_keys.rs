//! One change to the `authorized_keys` of the user Weft signs in as (decision 0070): one key's line added or
//! removed, every other line kept as it was, and the file written whole. Every adapter makes the change the same
//! way, running [`KeyEdit::script`] with [`KEY_EDIT_COMMAND`]; the fake applies it in memory with
//! [`KeyEdit::apply`], which the script is tested against with a real `sh`.

/// The command a key edit runs, with its script on standard input.
pub const KEY_EDIT_COMMAND: &str = "sh -s";

/// The script's first line, saying what it does: what the fake reads back.
const MARK: &str = "# weft: authorized_keys ";

/// One change to `authorized_keys`, by an OpenSSH public key line (`ssh-ed25519 AAAA… weft@srv_1`). A line
/// holds a key when one of its fields is the key's base64, so a comment or options a person added to it do not
/// hide it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEdit<'a> {
    /// Adds the line, unless a line holds its key already.
    Add(&'a str),
    /// Removes every line that holds the line's key.
    Drop(&'a str),
}

/// The line's key (its base64 field), when it is a public key line Weft would write: a key type, the key, and
/// at most a comment, in characters that need no quoting.
fn key_of(line: &str) -> Option<&str> {
    let safe = |field: &str| {
        !field.is_empty() && field.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=@._-".contains(&b))
    };
    let fields: Vec<&str> = line.split(' ').collect();
    let (kind, key) = match fields.as_slice() {
        [kind, key] | [kind, key, _] => (*kind, *key),
        _ => return None,
    };
    let known = kind.starts_with("ssh-") || kind.starts_with("ecdsa-");
    (known && fields.iter().all(|field| safe(field))).then_some(key)
}

/// Whether one line of the file holds `key`, as awk splits it: on spaces and tabs.
fn holds(line: &str, key: &str) -> bool {
    line.split([' ', '\t']).any(|field| field == key)
}

impl<'a> KeyEdit<'a> {
    fn line(&self) -> &'a str {
        match *self {
            Self::Add(line) | Self::Drop(line) => line,
        }
    }

    fn verb(&self) -> &'static str {
        match self {
            Self::Add(_) => "add",
            Self::Drop(_) => "drop",
        }
    }

    /// The file as the script leaves it, given what it held: `None` for a line Weft would not write. A file that
    /// does not exist reads as empty; dropping from one leaves it so.
    pub fn apply(&self, text: &str) -> Option<String> {
        let key = key_of(self.line())?;
        // Records as awk reads them: split on newlines, the last one ending at the file's end with or without one.
        let body = text.strip_suffix('\n').unwrap_or(text);
        let lines: Vec<&str> = if text.is_empty() { Vec::new() } else { body.split('\n').collect() };
        let held = lines.iter().any(|line| holds(line, key));
        let mut out = String::new();
        for line in lines {
            if matches!(self, Self::Add(_)) || !holds(line, key) {
                out.push_str(line);
                out.push('\n');
            }
        }
        if matches!(self, Self::Add(_)) && !held {
            out.push_str(self.line());
            out.push('\n');
        }
        Some(out)
    }

    /// The POSIX shell script that makes the change as the signed-in user: `None` for a line Weft would not
    /// write. It follows a symlinked file to the real one, keeps the file's mode, and replaces it whole with a
    /// rename, so sshd never reads half of it.
    pub fn script(&self) -> Option<String> {
        let line = self.line();
        let key = key_of(line)?;
        let (missing, awk) = match self {
            Self::Add(_) => (
                r#"[ -d "$HOME/.ssh" ] || mkdir -m 700 "$HOME/.ssh"
[ -e "$file" ] || : > "$file""#,
                r#"{ print; for (i = 1; i <= NF; i++) if ($i == ENVIRON["KEY"]) held = 1 }
END { if (!held) print ENVIRON["LINE"] }"#,
            ),
            Self::Drop(_) => (
                r#"[ -e "$file" ] || exit 0"#,
                r#"{ held = 0; for (i = 1; i <= NF; i++) if ($i == ENVIRON["KEY"]) held = 1 }
!held"#,
            ),
        };
        let verb = self.verb();
        Some(format!(
            r#"{MARK}{verb} {line}
set -eu
umask 077
file="$HOME/.ssh/authorized_keys"
{missing}
file=$(readlink -f "$file")
temp="$(dirname "$file")/.authorized_keys.weft.$$"
trap 'rm -f "$temp"' EXIT
mode=$(stat -c %a "$file")
KEY='{key}' LINE='{line}' awk '
{awk}' "$file" > "$temp"
chmod "$mode" "$temp"
mv -f "$temp" "$file"
"#
        ))
    }

    /// The edit a script makes, read back from its first line: what the fake does in place of running it.
    pub fn read(script: &'a [u8]) -> Option<Self> {
        let first = std::str::from_utf8(script).ok()?.lines().next()?;
        let edit = first.strip_prefix(MARK)?;
        if let Some(line) = edit.strip_prefix("add ") {
            return Some(Self::Add(line));
        }
        edit.strip_prefix("drop ").map(Self::Drop)
    }
}

#[cfg(test)]
#[path = "authorized_keys_tests.rs"]
mod tests;
