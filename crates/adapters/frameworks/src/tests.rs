use weft_adapter_fakes::MemoryFiles;
use weft_domain::{ManagerAsk, ManagerTool, Preset};

use super::*;

weft_testkit::framework_detector_contract!(PackageJson);

fn detect(files: &[(&str, &str)]) -> Preset {
    PackageJson.detect(&MemoryFiles::new(files), None).unwrap().expect("package.json is there")
}

fn named(files: &[(&str, &str)], framework: &str) -> Preset {
    PackageJson.detect(&MemoryFiles::new(files), Some(framework)).unwrap().unwrap()
}

fn web(preset: &Preset) -> Option<&str> {
    preset.services.iter().find(|s| s.kind == ServiceKind::Web).map(|s| s.command.as_str())
}

fn output(preset: &Preset) -> Option<&str> {
    preset.build.output_directory.as_deref()
}

#[test]
fn picks_the_package_manager_from_corepack_then_the_lockfile() {
    let bare = r#"{"name":"x"}"#;
    let corepack = r#"{"packageManager":"pnpm@10.28.0"}"#;
    let install = |files: &[(&str, &str)]| detect(files).build.install_command.unwrap();
    assert_eq!(install(&[("package.json", bare)]), "npm install");
    assert_eq!(install(&[("package.json", bare), ("yarn.lock", "")]), "yarn install");
    assert_eq!(install(&[("package.json", bare), ("bun.lockb", "")]), "bun install");
    assert_eq!(install(&[("package.json", corepack), ("package-lock.json", "{}")]), "pnpm install");
}

#[test]
fn builds_with_the_build_script_or_the_frameworks_own_command() {
    let scripted = r#"{"scripts":{"build":"astro check && astro build"},"devDependencies":{"astro":"5"}}"#;
    assert_eq!(detect(&[("package.json", scripted)]).build.build_command.as_deref(), Some("npm run build"));
    let bare = r#"{"devDependencies":{"astro":"5"}}"#;
    let preset = detect(&[("package.json", bare), ("pnpm-lock.yaml", "")]);
    assert_eq!(preset.build.build_command.as_deref(), Some("pnpm exec astro build"));
}

#[test]
fn runs_nextjs_as_a_server_unless_it_exports_files() {
    let next = r#"{"dependencies":{"next":"15"},"scripts":{"start":"next start"}}"#;
    let server = detect(&[("package.json", next)]);
    assert_eq!((web(&server), output(&server)), (Some("npm run start"), None));
    let config = "export default { output: 'export' };";
    let exported = detect(&[("package.json", next), ("next.config.mjs", config)]);
    assert_eq!((web(&exported), output(&exported)), (None, Some("out")));
    let unscripted = detect(&[("package.json", r#"{"dependencies":{"next":"15"}}"#)]);
    assert_eq!(web(&unscripted), Some("npx next start"));
}

#[test]
fn serves_static_frameworks_from_their_output_directory() {
    for (dependency, directory) in
        [("astro", "dist"), ("vite", "dist"), ("gatsby", "public"), ("react-scripts", "build")]
    {
        let package = format!(r#"{{"devDependencies":{{"{dependency}":"1"}}}}"#);
        let preset = detect(&[("package.json", &package)]);
        assert_eq!((output(&preset), web(&preset)), (Some(directory), None), "{dependency}");
    }
}

#[test]
fn runs_server_rendered_astro_with_its_node_adapter() {
    let package = r#"{"dependencies":{"astro":"5","@astrojs/node":"9"}}"#;
    let preset = detect(&[("package.json", package)]);
    assert_eq!(web(&preset), Some("node ./dist/server/entry.mjs"));
    assert_eq!(output(&preset), None);
}

#[test]
fn serves_sveltekit_the_way_its_adapter_builds_it() {
    let static_kit = r#"{"devDependencies":{"@sveltejs/kit":"2","@sveltejs/adapter-static":"3"}}"#;
    assert_eq!(output(&detect(&[("package.json", static_kit)])), Some("build"));
    let config =
        "import adapter from '@sveltejs/adapter-node';\nexport default { kit: { adapter: adapter() } };";
    let both = r#"{"devDependencies":{"@sveltejs/kit":"2","@sveltejs/adapter-node":"5","@sveltejs/adapter-static":"3"}}"#;
    let preset = detect(&[("package.json", both), ("svelte.config.js", config)]);
    assert_eq!(web(&preset), Some("node build"));
    assert!(preset.warnings.is_empty(), "{:?}", preset.warnings);
}

#[test]
fn builds_the_vercel_adapters_into_their_build_output() {
    let kit = r#"{"devDependencies":{"@sveltejs/kit":"2","@sveltejs/adapter-vercel":"5"}}"#;
    let astro = r#"{"dependencies":{"astro":"5","@astrojs/vercel":"8"}}"#;
    for package in [kit, astro] {
        let preset = detect(&[("package.json", package)]);
        assert_eq!(output(&preset), Some(".vercel/output/static"));
        assert!(preset.warnings.is_empty(), "{:?}", preset.warnings);
    }
}

#[test]
fn serves_sveltekits_adapter_auto_from_the_vercel_output_it_builds_and_names_an_adapter_weft_does_not_serve()
{
    let auto = r#"{"devDependencies":{"@sveltejs/kit":"2","@sveltejs/adapter-auto":"3"}}"#;
    let preset = detect(&[("package.json", auto)]);
    assert_eq!(output(&preset), Some(".vercel/output/static"));
    assert!(preset.warnings.is_empty(), "{:?}", preset.warnings);
    let netlify = r#"{"devDependencies":{"@sveltejs/kit":"2","@sveltejs/adapter-netlify":"4"}}"#;
    let config =
        "import adapter from '@sveltejs/adapter-netlify';\nexport default { kit: { adapter: adapter() } };";
    let preset = detect(&[("package.json", netlify), ("svelte.config.js", config)]);
    let keys: Vec<&str> = preset.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["kit.adapter"]);
    assert!(preset.warnings[0].message.contains("@sveltejs/adapter-node"));
    assert_eq!(web(&preset), Some("node build"));
}

#[test]
fn serves_a_react_router_spa_as_files_and_its_server_build_as_an_app() {
    let package = r#"{"devDependencies":{"@react-router/dev":"7"}}"#;
    let spa =
        detect(&[("package.json", package), ("react-router.config.ts", "export default { ssr: false };")]);
    assert_eq!(output(&spa), Some("build/client"));
    let server = detect(&[("package.json", package)]);
    assert_eq!(web(&server), Some("npx react-router-serve ./build/server/index.js"));
}

#[test]
fn asks_nitro_for_the_node_server_weft_runs_unless_the_apps_config_names_a_preset() {
    let env = |preset: &Preset| preset.build.env.get("NITRO_PRESET").cloned();
    let nuxt = r#"{"dependencies":{"nuxt":"3"}}"#;
    let nitro = r#"{"dependencies":{"nitropack":"2"}}"#;
    for (package, config) in [(nuxt, "nuxt.config.ts"), (nitro, "nitro.config.ts")] {
        assert_eq!(env(&detect(&[("package.json", package)])).as_deref(), Some("node-server"), "{config}");
        let plain = detect(&[("package.json", package), (config, "export default { srcDir: 'server' }")]);
        assert_eq!(env(&plain).as_deref(), Some("node-server"), "{config} names no preset");
        let named = "export default defineNuxtConfig({ nitro: { preset: 'vercel' } })";
        let vercel = detect(&[("package.json", package), (config, named)]);
        assert_eq!((env(&vercel), web(&vercel)), (None, Some("node .output/server/index.mjs")), "{config}");
    }
    let next = detect(&[("package.json", r#"{"dependencies":{"next":"15"}}"#)]);
    assert!(next.build.env.is_empty(), "{:?}", next.build.env);
}

#[test]
fn runs_nuxt_and_remix_as_servers() {
    let nuxt = detect(&[("package.json", r#"{"dependencies":{"nuxt":"3"}}"#)]);
    assert_eq!(web(&nuxt), Some("node .output/server/index.mjs"));
    let remix = r#"{"devDependencies":{"@remix-run/dev":"2"},"scripts":{"start":"remix-serve ./build/server/index.js"}}"#;
    assert_eq!(web(&detect(&[("package.json", remix)])), Some("npm run start"));
}

#[test]
fn builds_a_nitro_server_with_nitro_and_runs_what_it_builds_before_vite_as_vercel_does() {
    for package in
        [r#"{"devDependencies":{"nitropack":"2"}}"#, r#"{"dependencies":{"nitro":"3.0.0","vite":"7"}}"#]
    {
        let nitro = detect(&[("package.json", package)]);
        assert_eq!(nitro.build.framework.as_deref(), Some("nitro"), "{package}");
        assert_eq!(nitro.build.build_command.as_deref(), Some("npx nitro build"), "{package}");
        assert_eq!(web(&nitro), Some("node .output/server/index.mjs"), "{package}");
    }
    let nuxt = detect(&[("package.json", r#"{"dependencies":{"nuxt":"4","nitropack":"2"}}"#)]);
    assert_eq!(nuxt.build.framework.as_deref(), Some("nuxtjs"), "Nuxt is built on Nitro, and named first");
    let named_so = named(&[("package.json", r#"{"devDependencies":{"vite":"7"}}"#)], "nitro");
    assert_eq!(web(&named_so), Some("node .output/server/index.mjs"));
}

#[test]
fn runs_a_plain_node_server_with_its_start_script() {
    let preset = detect(&[("package.json", r#"{"scripts":{"start":"node server.js"}}"#), ("bun.lock", "")]);
    assert_eq!(preset.build.framework.as_deref(), Some("node"));
    assert_eq!(web(&preset), Some("bun run start"));
    assert_eq!(preset.build.build_command, None);
}

#[test]
fn serves_public_or_the_checkout_when_there_is_no_framework() {
    let package = r#"{"scripts":{"build":"node make-site.js"}}"#;
    let with_public = detect(&[("package.json", package), ("public/index.html", "hi")]);
    assert_eq!(output(&with_public), Some("public"));
    let bare = detect(&[("package.json", package)]);
    assert_eq!((output(&bare), web(&bare)), (None, None));
    assert_eq!(bare.build.framework.as_deref(), Some("other"));
}

#[test]
fn uses_the_framework_vercel_json_names() {
    let vite = r#"{"dependencies":{"vite":"6"}}"#;
    let preset = named(&[("package.json", vite)], "create-react-app");
    assert_eq!(preset.build.build_command.as_deref(), Some("npx react-scripts build"));
    assert_eq!(output(&preset), Some("build"));
    assert_eq!(named(&[("package.json", vite)], "sveltekit-1").build.framework.as_deref(), Some("sveltekit"));
}

#[test]
fn falls_back_to_detection_for_a_framework_it_has_no_preset_for() {
    let preset = named(&[("package.json", r#"{"dependencies":{"vite":"6"}}"#)], "blitzjs");
    assert_eq!(preset.build.framework.as_deref(), Some("vite"));
    assert_eq!(preset.warnings[0].key, "framework");
    assert!(preset.warnings[0].message.contains("`blitzjs`"));
}

#[test]
fn refuses_a_package_json_with_the_wrong_shapes() {
    for bad in ["[]", r#"{"scripts":"build"}"#, r#"{"packageManager":3}"#] {
        let error = PackageJson.detect(&MemoryFiles::new(&[("package.json", bad)]), None).unwrap_err();
        assert!(
            matches!(&error, ConfigError::Invalid { file, .. } if file == "package.json"),
            "{bad}: {error}"
        );
    }
}

#[test]
fn reads_dev_dependencies_and_the_dev_script() {
    let preset = detect(&[("package.json", r#"{"devDependencies":{"vite":"6"},"scripts":{"dev":"vite"}}"#)]);
    assert_eq!(preset.build.framework.as_deref(), Some("vite"));
    assert_eq!(preset.build.dev_command.as_deref(), Some("npm run dev"));
}

fn asks(files: &[(&str, &str)]) -> weft_domain::ToolchainAsk {
    detect(files).build.toolchain_ask.expect("a package.json asks for a runtime")
}

fn node(files: &[(&str, &str)]) -> Option<String> {
    asks(files).node.map(|ask| ask.to_string())
}

#[test]
fn asks_for_the_node_engines_names_then_nvmrc_then_node_version() {
    let engines = r#"{"engines":{"node":">=20 <23"}}"#;
    let bare = r#"{"name":"x"}"#;
    assert_eq!(
        node(&[("package.json", engines), (".nvmrc", "18")]).as_deref(),
        Some(">=20 <23 (engines.node)")
    );
    assert_eq!(
        node(&[("package.json", bare), (".nvmrc", "# ours\n\nlts/iron\n"), (".node-version", "20")])
            .as_deref(),
        Some("lts/iron (.nvmrc)")
    );
    assert_eq!(
        node(&[("package.json", bare), (".node-version", "v20.11.1\n")]).as_deref(),
        Some("v20.11.1 (.node-version)")
    );
    assert_eq!(node(&[("package.json", bare)]), None);
}

#[test]
fn warns_of_a_node_version_nobody_can_read_and_asks_for_none() {
    let preset = detect(&[("package.json", r#"{"engines":{"node":"banana"}}"#)]);
    assert_eq!(preset.build.toolchain_ask.and_then(|ask| ask.node), None);
    let warning = preset.warnings.iter().find(|w| w.key == "engines.node").expect("a warning");
    assert!(warning.message.contains("so the newest LTS release of Node is used"), "{}", warning.message);
}

#[test]
fn reads_the_bun_engines_names_and_warns_of_one_weft_cannot_run() {
    let bun = detect(&[("package.json", r#"{"engines":{"bun":"1.x"}}"#)]);
    assert_eq!(bun.build.bun, Some(1));
    assert!(bun.warnings.is_empty(), "{:?}", bun.warnings);
    let two = detect(&[("package.json", r#"{"engines":{"bun":">=2"}}"#)]);
    assert_eq!(two.build.bun, None);
    let warning = two.warnings.iter().find(|w| w.key == "engines.bun").expect("a warning");
    assert_eq!(warning.file, "package.json");
    assert!(warning.message.contains("so the app runs on Node"), "{}", warning.message);
    assert_eq!(detect(&[("package.json", "{}")]).build.bun, None);
}

#[test]
fn asks_for_the_package_manager_detection_chose_at_the_version_corepack_names() {
    let pinned = r#"{"packageManager":"pnpm@9.15.0+sha512.abc"}"#;
    let ask = asks(&[("package.json", pinned)]).manager.expect("pnpm");
    assert_eq!(
        (ask.tool, ask.version.map(|v| v.to_string()), ask.hash.as_deref()),
        (weft_domain::ManagerTool::Pnpm, Some("9.15.0".to_owned()), Some("sha512.abc"))
    );
    let locked = asks(&[("package.json", r#"{"name":"x"}"#), ("yarn.lock", "")]).manager.expect("yarn");
    assert_eq!((locked.tool, locked.version), (weft_domain::ManagerTool::Yarn, None));
    let berry = asks(&[("package.json", r#"{"packageManager":"yarn@4.5.3"}"#)]).manager.expect("yarn");
    assert_eq!(berry.tool, weft_domain::ManagerTool::YarnBerry);
    assert_eq!(asks(&[("package.json", r#"{"name":"x"}"#), ("package-lock.json", "{}")]).manager, None);
}

#[test]
fn an_app_in_a_workspace_takes_the_package_manager_of_the_nearest_folder_above_that_names_one() {
    let in_web = |files: &[(&str, &str)]| {
        PackageJson
            .detect(&MemoryFiles::in_folder(files, "apps/web"), None)
            .unwrap()
            .expect("apps/web/package.json")
    };
    let app = ("apps/web/package.json", r#"{"scripts":{"build":"vite build"}}"#);
    let pinned =
        in_web(&[("package.json", r#"{"packageManager":"pnpm@9.15.0"}"#), ("pnpm-lock.yaml", ""), app]);
    assert_eq!(pinned.build.install_command.as_deref(), Some("pnpm install"));
    let ask = pinned.build.toolchain_ask.and_then(|ask| ask.manager).expect("pnpm is asked for");
    assert_eq!(ask.version.map(|v| v.to_string()).as_deref(), Some("9.15.0"));
    let locked = in_web(&[("package.json", r#"{"private":true}"#), ("yarn.lock", ""), app]);
    assert_eq!(locked.build.install_command.as_deref(), Some("yarn install"));
    let nearest = in_web(&[("bun.lock", ""), ("apps/pnpm-lock.yaml", ""), app]);
    assert_eq!(
        nearest.build.install_command.as_deref(),
        Some("pnpm install"),
        "the folder nearest the app says"
    );
    let own_lock = in_web(&[("pnpm-lock.yaml", ""), ("apps/web/package-lock.json", "{}"), app]);
    assert_eq!(own_lock.build.install_command.as_deref(), Some("npm install"), "the app's own lockfile wins");
    let own_field = ("apps/web/package.json", r#"{"packageManager":"bun@1.2.0"}"#);
    let own = in_web(&[("package.json", r#"{"packageManager":"pnpm@9.15.0"}"#), own_field]);
    assert_eq!(
        own.build.install_command.as_deref(),
        Some("bun install"),
        "the app's own packageManager wins"
    );
    let broken = in_web(&[("package.json", "{ not json"), ("pnpm-lock.yaml", ""), app]);
    assert_eq!(
        broken.build.install_command.as_deref(),
        Some("pnpm install"),
        "a broken file above is not the app's"
    );
    assert_eq!(in_web(&[app]).build.install_command.as_deref(), Some("npm install"), "nothing anywhere: npm");
}

#[test]
fn asks_for_the_pnpm_its_lockfile_s_version_was_written_by_when_nothing_names_one() {
    let asked = |files: &[(&str, &str)]| detect(files).build.toolchain_ask.and_then(|ask| ask.manager);
    let app = ("package.json", r#"{"scripts":{"build":"vite build"}}"#);
    let lock = |version: &str| format!("lockfileVersion: {version}\n\nsettings:\n  autoInstallPeers: true\n");
    let nine = lock("'9.0'");
    assert_eq!(asked(&[app, ("pnpm-lock.yaml", &nine)]), Some(ManagerAsk::newest_of(ManagerTool::Pnpm, 10)));
    let six = lock("'6.0'");
    assert_eq!(asked(&[app, ("pnpm-lock.yaml", &six)]), Some(ManagerAsk::newest_of(ManagerTool::Pnpm, 8)));
    let old = lock("5.4");
    assert_eq!(asked(&[app, ("pnpm-lock.yaml", &old)]), Some(ManagerAsk::newest_of(ManagerTool::Pnpm, 7)));
    assert_eq!(
        asked(&[app, ("pnpm-lock.yaml", "")]),
        Some(ManagerAsk::latest(ManagerTool::Pnpm)),
        "unread: latest"
    );
    let pinned = ("package.json", r#"{"packageManager":"pnpm@9.15.0"}"#);
    let pin = asked(&[pinned, ("pnpm-lock.yaml", &nine)]).and_then(|ask| ask.version).map(|v| v.to_string());
    assert_eq!(pin.as_deref(), Some("9.15.0"), "packageManager wins over the lockfile");
    let workspace = PackageJson
        .detect(
            &MemoryFiles::in_folder(
                &[("pnpm-lock.yaml", &six), ("apps/web/package.json", app.1)],
                "apps/web",
            ),
            None,
        )
        .unwrap()
        .and_then(|preset| preset.build.toolchain_ask)
        .and_then(|ask| ask.manager);
    assert_eq!(workspace, Some(ManagerAsk::newest_of(ManagerTool::Pnpm, 8)), "the workspace's lockfile says");
}

#[test]
fn runs_a_server_made_for_vercel_from_its_entry_through_the_host_with_public_served_first() {
    let package = r#"{"dependencies":{"hono":"4"},"scripts":{"build":"tsc"}}"#;
    let entry = "import { Hono } from 'hono'\nexport default new Hono()";
    let preset = detect(&[("package.json", package), ("src/index.ts", entry), ("public/logo.svg", "<svg/>")]);
    assert_eq!(preset.build.framework.as_deref(), Some("hono"));
    assert_eq!(web(&preset), Some("node .weft/server-host.mjs src/index.ts"));
    assert_eq!(output(&preset), Some("public"));
    assert_eq!(preset.build.build_command.as_deref(), Some("npm run build"));
    let bare = detect(&[("package.json", package), ("src/index.ts", entry)]);
    assert_eq!(output(&bare), None);
}

#[test]
fn keeps_a_start_script_over_the_entry_vercel_would_run() {
    let package = r#"{"dependencies":{"express":"5"},"scripts":{"start":"node dist/server.js"}}"#;
    let preset = detect(&[("package.json", package), ("src/server.ts", "import express from 'express'")]);
    assert_eq!(preset.build.framework.as_deref(), Some("node"));
    assert_eq!(web(&preset), Some("npm run start"));
    let named =
        named(&[("package.json", package), ("src/server.ts", "import express from 'express'")], "express");
    assert_eq!(web(&named), Some("node .weft/server-host.mjs src/server.ts"));
}

#[test]
fn says_what_to_add_when_vercel_json_names_a_server_framework_with_no_entry() {
    let preset =
        named(&[("package.json", r#"{"dependencies":{"fastify":"5"}}"#), ("lib/main.js", "")], "fastify");
    assert_eq!(web(&preset), None);
    let keys: Vec<&str> = preset.warnings.iter().map(|w| w.key.as_str()).collect();
    assert_eq!(keys, ["fastify"]);
    assert!(preset.warnings[0].message.contains("start script"), "{:?}", preset.warnings);
}

#[test]
fn runs_a_plain_server_file_with_no_start_script_as_vercels_node_preset_does() {
    let preset = detect(&[("package.json", r#"{"name":"api"}"#), ("src/server.mjs", "")]);
    assert_eq!(preset.build.framework.as_deref(), Some("node"));
    assert_eq!(web(&preset), Some("node .weft/server-host.mjs src/server.mjs"));
    let entryless = detect(&[("package.json", r#"{"name":"api"}"#), ("index.js", "")]);
    assert_eq!(entryless.build.framework.as_deref(), Some("other"));
}
