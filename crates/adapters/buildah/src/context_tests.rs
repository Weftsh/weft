//! The build context must never hold `.weft-image` while buildah runs (a `COPY . .` would pack it).

use super::testing::{Own, With};

/// Regression: a revision's `.weft-image/rootfs` sits under the checkout that is also the build context.
/// Creating it before `buildah build` put Weft's own files in `COPY . .` (prettier/eslint/tsc then failed).
/// A wrapper refuses the build if `.weft-image` is in the context when buildah runs.
#[test]
fn keeps_weft_image_out_of_the_docker_build_context() {
    // buildah's last argument is the context; refuse if that folder already holds `.weft-image`.
    let own = Own::wrapped(
        "no-weft-image",
        "case \" $* \" in *' build '*)\n\
           for ctx; do :; done\n\
           echo asked >>\"${0%/*}/asked\"\n\
           if [ -e \"$ctx/.weft-image\" ]; then\n\
             echo \"weft-image leaked into build context: $ctx/.weft-image\" >&2\n\
             exit 42\n\
           fi;;\n\
         esac",
    );
    let text = "FROM scratch\nCOPY hello.txt /hello.txt\nCMD [\"/hello.txt\"]\n";
    let checkout = own.checkout("shop", &[("Dockerfile", text), ("hello.txt", "hi\n")]);
    let rootfs = checkout.join(".weft-image/rootfs");
    let built = own.build_as(&checkout, With { rootfs: Some(&rootfs), ..With::default() });
    let config = built.config.expect("buildah must not see .weft-image in the context");
    assert!(own.dir.path().join("asked").exists(), "the wrapper looked");
    assert_eq!(config.args(), ["/hello.txt"]);
    assert_eq!(std::fs::read_to_string(rootfs.join("hello.txt")).unwrap(), "hi\n");
    assert!(
        !rootfs.join(".weft-image").exists(),
        "the exported filesystem must not hold a nested .weft-image"
    );
}
