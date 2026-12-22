//! What a deployment runs, in the lines `weft deployments list` prints under it (decision 0080).

use weft_domain::{Cron, CronTask, Running, Site};

/// The most functions named one per line; past it, how many more there are.
const FUNCTIONS_NAMED: usize = 5;

/// Each thing `running` runs, one line each, as `runs: ...`, then the runtime it runs on (decision 0090).
pub(crate) fn lines(running: &Running) -> Vec<String> {
    let mut lines = vec![if running.no_site { no_site(&running.site) } else { site(&running.site) }];
    lines.extend(running.functions.iter().take(FUNCTIONS_NAMED).map(|f| format!("the function {f}")));
    if running.functions.len() > FUNCTIONS_NAMED {
        lines.push(format!("{} more functions", running.functions.len() - FUNCTIONS_NAMED));
    }
    lines.extend(running.workers.iter().map(|w| format!("the worker {}, `{}`", w.name, w.command)));
    lines.extend(running.crons.iter().map(cron));
    let mut lines: Vec<String> = lines.into_iter().map(|line| format!("runs: {line}")).collect();
    lines.extend(running.toolchain.map(|toolchain| format!("runs on {toolchain}")));
    lines
}

fn cron(cron: &Cron) -> String {
    match &cron.task {
        CronTask::Path(path) => format!("a cron calling {path} at {}", cron.schedule),
        CronTask::Command(command) => format!("a cron running `{command}` at {}", cron.schedule),
    }
}

fn site(site: &Site) -> String {
    match site {
        Site::Files { directory: Some(directory) } => {
            format!("the router, serving the files in `{directory}`")
        }
        Site::Files { directory: None } => "the router, serving the build's files".to_owned(),
        Site::Server { command, framework } => match framework.as_deref().and_then(framework_name) {
            Some(name) => format!("{name}'s server, `{command}`"),
            None => format!("a web process, `{command}`"),
        },
        Site::Image { dockerfile } => format!("the image `{dockerfile}` builds"),
        Site::Output => "a build output's routes, files and functions".to_owned(),
    }
}

/// The same for a deployment that answers no visitors: it runs only workers or crons (decision 0206).
fn no_site(built: &Site) -> String {
    match built {
        Site::Files { .. } | Site::Server { .. } | Site::Output => "nothing that answers visitors".to_owned(),
        Site::Image { .. } => format!("{}, which answers no visitors", site(built)),
    }
}

/// A framework's name as its makers write it, by the id `vercel.json` uses; none for a plain Node server.
fn framework_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "nextjs" => "Next.js",
        "nuxtjs" => "Nuxt",
        "nitro" => "Nitro",
        "remix" => "Remix",
        "hydrogen" => "Hydrogen",
        "react-router" => "React Router",
        "sveltekit" | "sveltekit-1" => "SvelteKit",
        "astro" => "Astro",
        "gatsby" => "Gatsby",
        "vite" => "Vite",
        "create-react-app" => "Create React App",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use weft_domain::{Cron, ManagerTool, ManagerVersion, Toolchain, Version, Worker};

    use super::*;

    #[test]
    fn says_which_node_and_package_manager_it_runs_on() {
        let mut node = running(Site::Server { command: "node server.js".to_owned(), framework: None });
        node.toolchain =
            Some(Toolchain { node: Version::new(22, 11, 0), manager: None, bun: None, program: None });
        assert_eq!(lines(&node), ["runs: a web process, `node server.js`", "runs on Node 22.11.0 with npm"]);
        let pnpm = ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 15, 0) };
        node.toolchain =
            Some(Toolchain { node: Version::new(20, 18, 1), manager: Some(pnpm), bun: None, program: None });
        assert_eq!(lines(&node).last().unwrap(), "runs on Node 20.18.1 with pnpm 9.15.0");
    }

    fn running(site: Site) -> Running {
        let (functions, workers, crons) = (Vec::new(), Vec::new(), Vec::new());
        Running { site, toolchain: None, functions, workers, crons, no_site: false }
    }

    #[test]
    fn names_the_framework_whose_server_answers() {
        let next = Site::Server { command: "npm start".to_owned(), framework: Some("nextjs".to_owned()) };
        assert_eq!(lines(&running(next)), ["runs: Next.js's server, `npm start`"]);
        let worker = "node .weft/server-host.mjs dist/worker/index.js --oxygen";
        let hydrogen = Site::Server { command: worker.to_owned(), framework: Some("hydrogen".to_owned()) };
        assert_eq!(lines(&running(hydrogen)), [format!("runs: Hydrogen's server, `{worker}`")]);
        let node = Site::Server { command: "node server.js".to_owned(), framework: Some("node".to_owned()) };
        assert_eq!(lines(&running(node)), ["runs: a web process, `node server.js`"]);
    }

    #[test]
    fn says_each_worker_and_cron_and_counts_functions_past_five() {
        let mut output = running(Site::Output);
        output.functions = (1..=7).map(|n| format!("fn{n}")).collect();
        output.workers = vec![Worker { name: "emails".to_owned(), command: "node mail.js".to_owned() }];
        output.crons =
            vec![Cron::path("/api/nightly", "0 3 * * *"), Cron::command("node digest.js", "0 8 * * *")];
        let said = lines(&output);
        assert_eq!(
            said.first().map(String::as_str),
            Some("runs: a build output's routes, files and functions")
        );
        assert!(
            said.contains(&"runs: the function fn5".to_owned())
                && !said.contains(&"runs: the function fn6".to_owned())
        );
        assert!(said.contains(&"runs: 2 more functions".to_owned()));
        assert!(said.contains(&"runs: the worker emails, `node mail.js`".to_owned()));
        assert!(said.contains(&"runs: a cron calling /api/nightly at 0 3 * * *".to_owned()));
        assert_eq!(
            said.last().map(String::as_str),
            Some("runs: a cron running `node digest.js` at 0 8 * * *")
        );
    }

    #[test]
    fn says_when_nothing_answers_visitors() {
        let mut worker = Running { no_site: true, ..running(Site::Files { directory: None }) };
        worker.workers = vec![Worker { name: "emails".to_owned(), command: "node mail.js".to_owned() }];
        assert_eq!(
            lines(&worker),
            ["runs: nothing that answers visitors", "runs: the worker emails, `node mail.js`"]
        );
        let image = Running { no_site: true, ..running(Site::Image { dockerfile: "Dockerfile".to_owned() }) };
        assert_eq!(lines(&image), ["runs: the image `Dockerfile` builds, which answers no visitors"]);
    }

    #[test]
    fn says_where_the_router_finds_a_site_s_files() {
        assert_eq!(
            lines(&running(Site::Files { directory: Some("out".to_owned()) })),
            ["runs: the router, serving the files in `out`"]
        );
        assert_eq!(
            lines(&running(Site::Image { dockerfile: "Dockerfile".to_owned() })),
            ["runs: the image `Dockerfile` builds"]
        );
    }
}
