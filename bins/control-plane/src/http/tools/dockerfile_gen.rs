//! Pure Next.js standalone Dockerfile + next.config snippet for Weft image apps.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub(super) struct NormalizedInput {
    pub package_manager: PackageManager,
    pub node_major: u32,
}

#[derive(Debug, Serialize)]
pub(super) struct DockerfileResult {
    pub dockerfile: String,
    pub next_config_snippet: String,
    pub notes: Vec<&'static str>,
}

fn install_line(pm: PackageManager) -> &'static str {
    match pm {
        PackageManager::Npm => "RUN npm ci",
        PackageManager::Pnpm => "RUN corepack enable && pnpm i --frozen-lockfile",
        PackageManager::Yarn => "RUN yarn --frozen-lockfile",
    }
}

fn lockfile_copy(pm: PackageManager) -> &'static str {
    match pm {
        PackageManager::Npm => "COPY package.json package-lock.json* ./",
        PackageManager::Pnpm => "COPY package.json pnpm-lock.yaml ./",
        PackageManager::Yarn => "COPY package.json yarn.lock ./",
    }
}

fn build_cmd(pm: PackageManager) -> &'static str {
    match pm {
        PackageManager::Npm => "RUN npm run build",
        PackageManager::Pnpm => "RUN corepack enable && pnpm run build",
        PackageManager::Yarn => "RUN yarn build",
    }
}

pub(super) fn generate(input: NormalizedInput) -> DockerfileResult {
    let node = input.node_major;
    let dockerfile = format!(
        r#"# syntax=docker/dockerfile:1
# Generated for Weft (FSL-1.1-ALv2). Listens on PORT; Weft injects it.
FROM node:{node}-alpine AS deps
WORKDIR /app
{lock}
{install}

FROM node:{node}-alpine AS builder
WORKDIR /app
COPY --from=deps /app/node_modules ./node_modules
COPY . .
ENV NEXT_TELEMETRY_DISABLED=1
# Requires next.config output: 'standalone' (snippet below).
{build}

FROM node:{node}-alpine AS runner
WORKDIR /app
ENV NODE_ENV=production
ENV NEXT_TELEMETRY_DISABLED=1
ENV HOSTNAME=0.0.0.0
# Weft injects PORT; pasta maps it. Default 3000 matches Next standalone.
ENV PORT=3000
EXPOSE 3000
COPY --from=builder /app/public ./public
COPY --from=builder /app/.next/standalone ./
COPY --from=builder /app/.next/static ./.next/static
# No USER (Weft ignores it). No HEALTHCHECK (Weft checks the port).
CMD ["node", "server.js"]
"#,
        lock = lockfile_copy(input.package_manager),
        install = install_line(input.package_manager),
        build = build_cmd(input.package_manager),
    );

    DockerfileResult {
        dockerfile,
        next_config_snippet: "/** @type {import('next').NextConfig} */\nconst nextConfig = { output: 'standalone' };\nmodule.exports = nextConfig;\n"
            .to_owned(),
        notes: vec![
            "A Dockerfile in the project root makes this an image app (decision 0077); platform.json, vercel.json and a Procfile win over it.",
            "Weft sets PORT; the image must listen on it (HOSTNAME=0.0.0.0).",
            "Do not add USER or HEALTHCHECK; Weft ignores both.",
            "Without a Dockerfile, Weft already runs Next.js with next build && next start.",
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_standalone_dockerfile_for_pnpm() {
        let result = generate(NormalizedInput { package_manager: PackageManager::Pnpm, node_major: 22 });
        assert!(result.dockerfile.contains("node:22-alpine"));
        assert!(result.dockerfile.contains("pnpm i --frozen-lockfile"));
        assert!(result.dockerfile.contains("CMD [\"node\", \"server.js\"]"));
        assert!(result.next_config_snippet.contains("standalone"));
        assert_eq!(result.notes.len(), 4);
    }
}
