//! `weft-load latency|storm <url> [--host H] [--expect TEXT] [--requests N] [--concurrency C] [--warmup W]
//! [--limit-ms M] [--every]`: the run's answers as JSON on standard output (decision 0118).

use std::time::Duration;

use anyhow::{Context, bail};
use weft_load::{Ask, latency, storm, summary};

const USAGE: &str = "usage: weft-load latency|storm <url> [--host H] [--expect TEXT] [--requests N] \
                     [--concurrency C] [--warmup W] [--limit-ms M] [--every]";

struct Run {
    storm: bool,
    ask: Ask,
    requests: usize,
    concurrency: usize,
    warmup: usize,
    every: bool,
}

fn parse(args: &[String]) -> anyhow::Result<Run> {
    let (kind, url) = match args {
        [kind, url, ..] => (kind.as_str(), url),
        _ => bail!("{USAGE}"),
    };
    let storm = match kind {
        "latency" => false,
        "storm" => true,
        other => bail!("no such run: {other}\n{USAGE}"),
    };
    let mut run = Run {
        storm,
        ask: Ask {
            url: url.parse().with_context(|| format!("not a URL: {url}"))?,
            host: None,
            expect: None,
            limit: Duration::from_secs(30),
        },
        requests: if storm { 50 } else { 2000 },
        concurrency: 1,
        warmup: if storm { 0 } else { 200 },
        every: false,
    };
    let mut rest = args.iter().skip(2);
    while let Some(flag) = rest.next() {
        if flag == "--every" {
            run.every = true;
            continue;
        }
        let value = rest.next().with_context(|| format!("{flag} needs a value"))?;
        let number = || value.parse::<usize>().with_context(|| format!("{flag} takes a number, not {value}"));
        match flag.as_str() {
            "--host" => run.ask.host = Some(value.clone()),
            "--expect" => run.ask.expect = Some(value.clone()),
            "--requests" => run.requests = number()?,
            "--concurrency" => run.concurrency = number()?,
            "--warmup" => run.warmup = number()?,
            "--limit-ms" => run.ask.limit = Duration::from_millis(number()? as u64),
            other => bail!("no such flag: {other}\n{USAGE}"),
        }
    }
    Ok(run)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = parse(&args)?;
    let answers = if run.storm {
        storm(&run.ask, run.requests).await
    } else {
        latency(&run.ask, run.requests, run.concurrency, run.warmup).await
    };
    println!("{}", summary(&answers, run.every));
    Ok(())
}
