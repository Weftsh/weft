//! Which branch names and commit ids a deploy may ask for.
//!
//! A branch or commit reaches `git` on a server as an argument, so one that `git` could read as an option
//! (`--upload-pack=…`) or that no repository could hold is refused before anything is queued. Branch names
//! follow `git check-ref-format --branch`; a commit is its full id, because a server fetches exactly one
//! commit and a remote only gives one out by its full id.

/// Why a branch or commit was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RefError {
    #[error("`{0}` is not a branch name git allows")]
    Branch(String),
    #[error("`{0}` is not a commit id: a commit is its full id, 40 (or 64) hexadecimal characters")]
    Commit(String),
}

/// The longest branch name accepted; git allows longer, GitHub does not.
const LONGEST_BRANCH: usize = 255;

/// Whether `name` is a branch name git allows, and never one git could read as an option.
pub fn check_branch(name: &str) -> Result<(), RefError> {
    let refused = || RefError::Branch(name.to_owned());
    let forbidden = |c: char| c.is_ascii_control() || " ~^:?*[\\".contains(c);
    if name.is_empty()
        || name.len() > LONGEST_BRANCH
        || name.starts_with(['-', '/', '.'])
        || name.ends_with(['/', '.'])
        || name.ends_with(".lock")
        || name == "@"
        || name.contains("..")
        || name.contains("//")
        || name.contains("@{")
        || name.contains("/.")
        || name.contains(".lock/")
        || name.chars().any(forbidden)
    {
        return Err(refused());
    }
    Ok(())
}

/// Whether `id` is a full commit id: 40 hexadecimal characters (SHA-1) or 64 (SHA-256).
pub fn check_commit(id: &str) -> Result<(), RefError> {
    if matches!(id.len(), 40 | 64) && id.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(RefError::Commit(id.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_branch_names_people_use() {
        for name in
            ["main", "feature/checkout", "fix-123", "release/2026.12", "dependabot/npm/next-16.1.0", "a"]
        {
            assert_eq!(check_branch(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn refuses_a_branch_git_could_read_as_an_option() {
        for name in ["--upload-pack=touch /tmp/x", "-b", "-"] {
            assert_eq!(check_branch(name), Err(RefError::Branch(name.to_owned())), "{name}");
        }
    }

    #[test]
    fn refuses_a_branch_name_git_does_not_allow() {
        let long = "a".repeat(256);
        for name in [
            "", "a b", "a..b", "a~1", "a^", "a:b", "a?", "a*", "a[b", "a\\b", "a\u{7f}", "a\nb", "/a", "a/",
            "a//b", "a.lock", "a.lock/b", "a/.b", ".a", "a.", "@", "a@{1}", &long,
        ] {
            assert!(check_branch(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn takes_a_full_commit_id_in_either_case() {
        assert_eq!(check_commit(&"a".repeat(40)), Ok(()));
        assert_eq!(check_commit("0123456789ABCDEFabcdef0123456789abcdef01"), Ok(()));
        assert_eq!(check_commit(&"f".repeat(64)), Ok(()));
    }

    #[test]
    fn refuses_anything_but_a_full_commit_id() {
        for id in
            ["", "abc1234", &"a".repeat(39), &"a".repeat(41), &"g".repeat(40), "--upload-pack=touch /tmp/x"]
        {
            assert_eq!(check_commit(id), Err(RefError::Commit(id.to_owned())), "{id}");
        }
    }
}
