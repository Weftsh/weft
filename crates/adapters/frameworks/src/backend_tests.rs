use weft_adapter_fakes::MemoryFiles;

use super::*;

fn package(json: &str) -> Package {
    Package::parse(json.as_bytes()).unwrap()
}

#[test]
fn reads_an_import_the_way_vercels_presets_match_it() {
    for text in [
        "import express from 'express';",
        "import { Hono } from \"express\"",
        "const express = require('express')",
        "const express = require( 'express' )",
        "const { default: app } = await import(\"express\")",
        "import 'express';",
    ] {
        assert!(imports(text, "express"), "{text}");
    }
    for text in [
        "import router from 'express/lib/router'",
        "import x from 'express-session'",
        "const name = 'express'",
        "myrequire('express')",
        "// nothing here",
    ] {
        assert!(!imports(text, "express"), "{text}");
    }
    assert!(imports("import { NestFactory } from '@nestjs/core';", "@nestjs/core"));
}

#[test]
fn finds_the_entry_in_the_files_and_order_vercel_looks_in() {
    let express = "import express from 'express'";
    let files =
        MemoryFiles::new(&[("src/index.ts", express), ("server.js", express), ("README.md", express)]);
    assert_eq!(Backend::Express.entry(&files).as_deref(), Some("server.js"));
    let files =
        MemoryFiles::new(&[("src/index.ts", express), ("index.cjs", "console.log('no import here')")]);
    assert_eq!(Backend::Express.entry(&files).as_deref(), Some("src/index.ts"));
    let nest = "import { NestFactory } from '@nestjs/core'";
    let files = MemoryFiles::new(&[("index.ts", nest), ("src/main.ts", nest)]);
    assert_eq!(Backend::NestJs.entry(&files).as_deref(), Some("src/main.ts"));
}

#[test]
fn needs_both_the_dependency_and_an_entry_that_imports_it() {
    let hono = "import { Hono } from 'hono'";
    let files = MemoryFiles::new(&[("src/index.ts", hono)]);
    assert_eq!(Backend::detect(&package(r#"{"dependencies":{"hono":"4"}}"#), &files), Some(Backend::Hono));
    assert_eq!(Backend::detect(&package(r#"{"dependencies":{"express":"5"}}"#), &files), None);
    let elsewhere = MemoryFiles::new(&[("lib/index.ts", hono)]);
    assert_eq!(Backend::detect(&package(r#"{"dependencies":{"hono":"4"}}"#), &elsewhere), None);
}

#[test]
fn takes_nestjs_over_the_express_it_runs_on() {
    let both =
        package(r#"{"dependencies":{"express":"5","@nestjs/core":"11","@nestjs/platform-express":"11"}}"#);
    let files = MemoryFiles::new(&[
        ("src/main.ts", "import { NestFactory } from '@nestjs/core'"),
        ("src/app.ts", "import express from 'express'"),
    ]);
    assert_eq!(Backend::detect(&both, &files), Some(Backend::NestJs));
}

#[test]
fn finds_a_plain_servers_file_whatever_it_imports() {
    assert_eq!(server_entry(&MemoryFiles::new(&[("src/server.ts", "")])).as_deref(), Some("src/server.ts"));
    assert_eq!(server_entry(&MemoryFiles::new(&[("index.js", "")])), None);
    assert_eq!(command("src/server.ts"), "node .weft/server-host.mjs src/server.ts");
}

#[test]
fn knows_each_framework_by_vercels_id() {
    for backend in Backend::ALL {
        assert_eq!(Backend::from_id(backend.id()), Some(backend));
    }
    assert_eq!(Backend::from_id("nextjs"), None);
}
