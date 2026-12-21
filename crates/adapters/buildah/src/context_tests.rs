//! The build context must never hold `.weft-image` while buildah runs (a `COPY . .` would pack it).

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use weft_ports::{ImageBuild, ImageBuilder};

use super::*;

fn which_buildah() -> PathBuf {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join("buildah"))
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("buildah"))
}

/// Regression: a revision's `.weft-image/rootfs` sits under the checkout that is also the build context.
/// Creating it before `buildah build` put Weft's own files in `COPY . .` (prettier/eslint/tsc then failed).
/// A wrapper refuses the build if `.weft-image` is in the context when buildah runs.
#[test]
fn keeps_weft_image_out_of_the_docker_build_context() {
    let dir = weft_testkit::TempDir::new("buildah-no-weft-image");
    let context = dir.path().join("checkout");
    std::fs::create_dir_all(&context).unwrap();
    std::fs::write(
        context.join("Dockerfile"),
        "FROM scratch\nCOPY hello.txt /hello.txt\nCMD [\"/hello.txt\"]\n",
    )
    .unwrap();
    std::fs::write(context.join("hello.txt"), "hi\n").unwrap();
    let rootfs = context.join(".weft-image/rootfs");

    let wrapper = dir.path().join("buildah");
    let real = which_buildah();
    // buildah's last argument is the context; refuse if that folder already holds `.weft-image`.
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n\
             if [ \"$1\" = build ]; then\n\
               for ctx; do :; done\n\
               if [ -e \"$ctx/.weft-image\" ]; then\n\
                 echo \"weft-image leaked into build context: $ctx/.weft-image\" >&2\n\
                 exit 42\n\
               fi\n\
             fi\n\
             exec '{}' \"$@\"\n",
            real.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();

    let config = Buildah::at(wrapper)
        .build(&ImageBuild {
            context: &context,
            dockerfile: "Dockerfile",
            tag: "localhost/weft-buildah-no-weft-image:latest",
            args: &[],
            rootfs: &rootfs,
            timeout: std::time::Duration::from_secs(120),
            output: None,
        })
        .expect("buildah must not see .weft-image in the context");
    assert_eq!(config.args(), ["/hello.txt"]);
    assert_eq!(std::fs::read_to_string(rootfs.join("hello.txt")).unwrap(), "hi\n");
    assert!(
        !rootfs.join(".weft-image").exists(),
        "the exported filesystem must not hold a nested .weft-image"
    );
}
