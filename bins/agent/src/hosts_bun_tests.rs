//! The Bun beside a function host on Node (decision 0159), as it runs: what a visitor gets when that Bun stops.

use super::running_tests::{Host, engines};

const THROWS: &str = "export default (req, res) => {
      setTimeout(() => { throw new Error('nobody caught this'); }, 1);
    };";
const PLAIN: &str = "export const GET = () => new Response(`process ${process.pid}`);";

/// A Bun on its way out takes no more requests; the next one asked for starts another at once.
#[test]
fn a_bun_ended_by_an_exception_is_followed_by_another_at_once() {
    for bun in engines() {
        let host =
            Host::output(bun, &[("throws", THROWS, true), ("plain", PLAIN, true), ("node", PLAIN, false)]);
        let process = |name: &str| {
            let answered = host.get(name, &format!("/api/{name}"));
            assert!(answered.starts_with("HTTP/1.1 200"), "{bun}: {answered}{}", host.said());
            answered.split("process ").nth(1).unwrap().to_owned()
        };
        let (first, node) = (process("plain"), process("node"));
        assert_ne!(first, node);
        let failed = host.get("throws", "/api/throws");
        assert!(failed.starts_with("HTTP/1.1 500"), "{bun}: {failed}{}", host.said());
        assert_ne!(process("plain"), first, "{bun}: another Bun answers");
        assert_eq!(process("node"), node, "the functions on Node go on");
    }
}
