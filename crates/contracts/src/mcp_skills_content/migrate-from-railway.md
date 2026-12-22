---
name: migrate-from-railway
description: Move an app from Railway to Weft — map services to a Procfile or Dockerfile, bring env vars over safely, connect a server or cloud account, and cut traffic after a green preview.
---

# Migrate from Railway to Weft

## Steps

1. Identify how the Railway service starts (Dockerfile, Nixpacks, or start command). On Weft prefer a `Dockerfile`, `Procfile`, or a supported framework's defaults.
2. Create a Weft project for the GitHub repo (`create_project`).
3. Connect a server (`connect_server`) or a cloud account (`connect_cloud`) so builds have somewhere to run.
4. Move variables with `set_env`. Use URL elicitation for secrets and API keys.
5. Deploy a preview; fix build failures from `get_build_log`.
6. Attach the custom domain; wait for TLS; then switch DNS from Railway.
7. Remove the Railway service only after production answers on Weft.

## Notes

- Background workers map to Procfile `worker` processes; crons to Procfile `cron` lines or platform.json crons.
- Idle apps freeze on Weft so one server can hold many previews.
