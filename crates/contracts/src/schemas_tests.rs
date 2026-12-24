use serde::Serialize;
use serde::de::DeserializeOwned;
use weft_domain::{
    Cron, CronTask, DiskWrites, Fullness, ManagerTool, ManagerVersion, MinuteTotals, ProgramVersion,
    ProjectBuild, Running, ScreenshotToken, Site, SiteProgram, SmokeTest, Toolchain, Version, Worker,
};

use super::*;

/// The domain's value and its shape write the same JSON, and each reads what the other writes.
fn same<D: Serialize + DeserializeOwned, S: Serialize + DeserializeOwned>(domain: &D) {
    let json = serde_json::to_value(domain).unwrap();
    let shape: S =
        serde_json::from_value(json.clone()).unwrap_or_else(|e| panic!("the shape refuses {json}: {e}"));
    let written = serde_json::to_value(&shape).unwrap();
    assert_eq!(written, json, "the shape writes it otherwise");
    let back: D = serde_json::from_value(written).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), json);
}

// Struct literals, so a field the domain adds fails to build here until its shape has it too; and a match on every
// variant of each enum, for the same reason.

fn version() -> Version {
    Version { major: 22, minor: 11, patch: 0 }
}

fn every_site() -> Vec<Site> {
    let sites = vec![
        Site::Files { directory: Some("dist".into()) },
        Site::Files { directory: None },
        Site::Server { command: "node server.js".into(), framework: Some("Next.js".into()) },
        Site::Server { command: "node server.js".into(), framework: None },
        Site::Image { dockerfile: "Dockerfile".into() },
        Site::Output,
    ];
    for site in &sites {
        match site {
            Site::Files { .. } | Site::Server { .. } | Site::Image { .. } | Site::Output => {}
        }
    }
    sites
}

fn every_tool() -> Vec<ManagerTool> {
    let tools = vec![ManagerTool::Pnpm, ManagerTool::Yarn, ManagerTool::YarnBerry, ManagerTool::Bun];
    for tool in &tools {
        match tool {
            ManagerTool::Pnpm | ManagerTool::Yarn | ManagerTool::YarnBerry | ManagerTool::Bun => {}
        }
    }
    tools
}

#[test]
fn a_running_deployment_is_written_as_its_shape_says() {
    for site in every_site() {
        for tool in every_tool() {
            let tasks = [CronTask::Path("/api/cron".into()), CronTask::Command("npm run nightly".into())];
            for task in &tasks {
                match task {
                    CronTask::Path(_) | CronTask::Command(_) => {}
                }
            }
            let running = Running {
                site: site.clone(),
                toolchain: Some(Toolchain {
                    node: version(),
                    manager: Some(ManagerVersion {
                        tool,
                        version: Version { major: 9, minor: 12, patch: 0 },
                    }),
                    bun: None,
                    program: None,
                }),
                functions: vec!["api/hello".into()],
                workers: vec![Worker { name: "queue".into(), command: "node queue.js".into() }],
                crons: tasks
                    .iter()
                    .map(|task| Cron { task: task.clone(), schedule: "0 3 * * *".into() })
                    .collect(),
                no_site: true,
            };
            same::<_, RunningShape>(&running);
        }
        let (functions, workers, crons) = (vec![], vec![], vec![]);
        let bare = Running { site, toolchain: None, functions, workers, crons, no_site: false };
        same::<_, RunningShape>(&bare);
    }
    same::<_, ToolchainShape>(&Toolchain { node: version(), manager: None, bun: None, program: None });
    same::<_, ToolchainShape>(&Toolchain {
        node: version(),
        manager: None,
        bun: Some(version()),
        program: None,
    });
    for program in SiteProgram::ALL {
        let program = Some(ProgramVersion { program, version: version() });
        same::<_, ToolchainShape>(&Toolchain { node: version(), manager: None, bun: None, program });
    }
}

#[test]
fn a_smoke_test_is_written_as_its_shape_says() {
    let screenshot = ScreenshotToken::try_from("0123456789abcdef0123456789abcdef".to_string()).unwrap();
    let full =
        SmokeTest { status: Some(200), millis: 312, note: Some("slow".into()), screenshot: Some(screenshot) };
    same::<_, SmokeTestShape>(&full);
    same::<_, SmokeTestShape>(&SmokeTest { status: None, millis: 60_000, note: None, screenshot: None });
}

#[test]
fn a_minute_is_written_as_its_shape_says() {
    let full = MinuteTotals {
        requests: 10,
        ok: 7,
        redirects: 1,
        client_errors: 1,
        server_errors: 1,
        p50_us: 900,
        p95_us: 4_000,
        bytes_out: 12_345,
        cpu_ms: Some(80),
        memory_mb: Some(120),
        fullest: Some(Fullness { used_mb: 84, limit_mb: 512 }),
    };
    same::<_, MinuteTotalsShape>(&full);
    same::<_, MinuteTotalsShape>(&MinuteTotals { cpu_ms: None, memory_mb: None, fullest: None, ..full });
}

#[test]
fn disk_writes_and_build_settings_are_written_as_their_shapes_say() {
    same::<_, DiskWritesShape>(&DiskWrites { files: 3, bytes: 4_096, places: vec!["data/uploads/".into()] });
    same::<_, DiskWritesShape>(&DiskWrites { files: 0, bytes: 0, places: vec![] });
    let build = ProjectBuild {
        install_command: Some("pnpm install".into()),
        build_command: Some("pnpm build".into()),
        output_directory: Some("dist".into()),
        dev_command: Some("pnpm dev".into()),
        dockerfile_path: Some("ci_cd/Dockerfile".into()),
        node_version: Some("22.x".into()),
    };
    same::<_, ProjectBuildShape>(&build);
    same::<_, ProjectBuildShape>(&ProjectBuild::default());
}
