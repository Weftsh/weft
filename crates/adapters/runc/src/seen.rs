//! Where a container sees the build it runs (decision 0156): at one path, `/weft/build`, whichever revision it is and
//! wherever the server keeps it, as Vercel builds every deployment at one path. A cache that records paths, as
//! webpack's does, then finds on the next build what this one wrote.

use std::path::{Path, PathBuf};

/// Where every container sees its build.
pub(crate) const BUILD: &str = "/weft/build";

/// `path`, in `build` on the server, as the container sees it: at `BUILD`. A path outside `build` is its own.
pub(crate) fn inside(build: &Path, path: &Path) -> PathBuf {
    match path.strip_prefix(build) {
        Ok(rest) if rest.as_os_str().is_empty() => PathBuf::from(BUILD),
        Ok(rest) => Path::new(BUILD).join(rest),
        Err(_) => path.to_path_buf(),
    }
}

/// A variable's value with each path in `build` it names named at `BUILD`: the build itself, or a path under it,
/// wherever it stands in the value (`--import="<build>/x.mjs"`). A longer name that only starts with the build's
/// (`<build>0`, `<build>.old`) is another folder, and left as it is.
pub(crate) fn named(build: &Path, value: &str) -> String {
    let Some(build) = build.to_str().filter(|build| build.len() > 1) else { return value.to_owned() };
    let mut seen = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find(build) {
        let after = &rest[at + build.len()..];
        let whole = after.chars().next().is_none_or(|next| !continues_a_name(next));
        seen.push_str(&rest[..at]);
        seen.push_str(if whole { BUILD } else { build });
        rest = after;
    }
    seen.push_str(rest);
    seen
}

/// Whether `c` may carry on a file's name: a letter or digit, or one of the marks names are made with.
fn continues_a_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '~' | '+' | '@')
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "/var/lib/weft/builds/prj_1/rev_1";

    #[test]
    fn sees_a_folder_in_the_build_at_its_place_under_the_one_path() {
        let build = Path::new(AT);
        assert_eq!(
            inside(build, build).to_str(),
            Some(BUILD),
            "with no slash after it, as a working directory is shown"
        );
        assert_eq!(inside(build, &build.join("apps/web")), Path::new("/weft/build/apps/web"));
        assert_eq!(
            inside(build, Path::new("/var/lib/weft/toolchains/node")),
            Path::new("/var/lib/weft/toolchains/node")
        );
        assert_eq!(
            inside(build, Path::new("/var/lib/weft/builds/prj_1/rev_10")),
            Path::new("/var/lib/weft/builds/prj_1/rev_10")
        );
    }

    #[test]
    fn names_each_path_in_the_build_a_value_holds_at_the_one_path() {
        let build = Path::new(AT);
        let preload =
            format!("--import=\"{AT}/apps/web/.weft/functions-preload.mjs\" --max-old-space-size=512");
        assert_eq!(
            named(build, &preload),
            "--import=\"/weft/build/apps/web/.weft/functions-preload.mjs\" --max-old-space-size=512"
        );
        assert_eq!(named(build, AT), BUILD);
        assert_eq!(named(build, &format!("{AT}/a:{AT}/b")), "/weft/build/a:/weft/build/b");
        assert_eq!(named(build, "postgres://db"), "postgres://db");
    }

    #[test]
    fn leaves_a_folder_whose_name_only_starts_with_the_builds() {
        let build = Path::new(AT);
        for other in [format!("{AT}0/x"), format!("{AT}.old"), format!("{AT}_copy"), format!("{AT}-2")] {
            assert_eq!(named(build, &other), other);
        }
        assert_eq!(named(Path::new("/"), "/etc/hosts"), "/etc/hosts", "a build at the root names nothing");
    }
}
