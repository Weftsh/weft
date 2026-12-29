# What each MCP tool tells a client about itself

Made from `Operation::title` and `Operation::effect` in this crate's catalog: after changing one, run `WEFT_WRITE=1 cargo nextest run -p weft-contracts mcp_tools` (a test fails until you do).

| Tool | Title | `readOnlyHint` | `destructiveHint` | `idempotentHint` | `openWorldHint` |
| --- | --- | --- | --- | --- | --- |
| `list_abuse` | List abuse reports and takedowns | yes | no | yes | yes |
| `take_down_project` | Take down a project | no | yes | yes | no |
| `restore_project` | Restore a project that was taken down | no | no | yes | no |
| `dismiss_report` | Dismiss an abuse report | no | yes | yes | no |
| `get_access` | Show who can open a project | yes | no | yes | no |
| `allow_access` | Let someone open previews | no | yes | yes | no |
| `deny_access` | Stop letting someone open previews | no | yes | yes | no |
| `protect_production` | Turn sign-in on production on or off | no | yes | yes | no |
| `make_private` | Make a project private or public | no | yes | yes | no |
| `create_share_link` | Create a preview share link | no | yes | no | no |
| `list_share_links` | List preview share links | yes | no | yes | no |
| `revoke_share_link` | Revoke a preview share link | no | yes | yes | no |
| `agent_rollout` | Show the agent rollout | yes | no | yes | no |
| `halt_agent_rollout` | Halt the agent rollout | no | yes | yes | yes |
| `secret_key_status` | Show the status of a secret key change | yes | no | yes | no |
| `upload_blob` | Get a link to upload a file | no | yes | yes | yes |
| `blob_url` | Get a link to a file | no | no | yes | yes |
| `list_blobs` | List a project's files | yes | no | yes | yes |
| `delete_blob` | Delete a file | no | yes | yes | yes |
| `create_upload` | Get a link to upload a folder to deploy | no | no | no | no |
| `connect_cloud` | Connect a cloud account | no | yes | yes | yes |
| `list_clouds` | List cloud accounts | yes | no | yes | no |
| `disconnect_cloud` | Disconnect a cloud account | no | yes | yes | yes |
| `set_cloud_scaling` | Set autoscaling for a cloud account | no | yes | yes | yes |
| `set_cloud_limit` | Set a cloud account's server limit | no | yes | yes | yes |
| `set_cloud_size` | Set the size of new cloud servers | no | yes | yes | yes |
| `list_cloud_sizes` | List a cloud account's server sizes | yes | no | yes | yes |
| `list_cloud_sizes_for_token` | List server sizes before connecting a cloud | yes | no | yes | yes |
| `list_activity` | Show the activity log | yes | no | yes | no |
| `label_server` | Set what a server runs | no | yes | yes | yes |
| `send_weft_logs` | Turn sending of Weft's own logs on or off | no | yes | yes | yes |
| `create_server` | Create a cloud server | no | no | no | yes |
| `destroy_server` | Destroy a cloud server | no | yes | yes | yes |
| `show_billing` | Show the plan and billing | yes | no | yes | no |
| `start_checkout` | Get a link to pay for the plan | no | no | yes | yes |
| `open_billing_portal` | Get a link to the billing portal | no | no | no | yes |
| `show_referrals` | Show your referrals | yes | no | yes | no |
| `copied_referral_link` | Record a copied referral link | no | no | no | no |
| `show_edge` | Show edge mode | yes | no | yes | no |
| `enable_edge` | Turn on edge mode | no | no | yes | yes |
| `disable_edge` | Turn off edge mode | no | yes | yes | yes |
| `get_firewall` | Show a project's firewall | yes | no | yes | no |
| `block_addresses` | Block an IP address or range | no | yes | yes | no |
| `allow_addresses` | Allow an IP address or range | no | yes | yes | no |
| `remove_firewall_rule` | Remove a firewall rule | no | yes | yes | no |
| `set_rate_limit` | Set a rate limit | no | yes | yes | no |
| `set_cloudflare_in_front` | Turn Cloudflare in front on or off | no | yes | yes | no |
| `list_marketplace_catalog` | Browse marketplace templates | yes | no | yes | no |
| `list_marketplace_services` | List marketplace services | yes | no | yes | no |
| `get_marketplace_service` | Show a marketplace service | yes | no | yes | no |
| `provision_marketplace_service` | Provision a marketplace service | no | no | yes | yes |
| `delete_marketplace_service` | Delete a marketplace service | no | yes | yes | no |
| `link_marketplace_service` | Link a marketplace service to a project | no | yes | yes | no |
| `unlink_marketplace_service` | Unlink a marketplace service from a project | no | yes | yes | no |
| `configure_marketplace_backup` | Set up backups for a marketplace service | no | yes | yes | yes |
| `backup_marketplace_service` | Back up a marketplace service | no | no | no | yes |
| `list_marketplace_backups` | List a marketplace service's backups | yes | no | yes | no |
| `restore_marketplace_service` | Restore a marketplace service from a backup | no | yes | no | yes |
| `list_networks` | List private networks | yes | no | yes | no |
| `get_network` | Show a private network | yes | no | yes | no |
| `create_network` | Create a private network | no | no | yes | no |
| `delete_network` | Delete a private network | no | yes | yes | no |
| `add_to_network` | Add a project to a private network | no | yes | yes | no |
| `remove_from_network` | Remove a project from a private network | no | yes | yes | no |
| `let_previews_reach_production` | Set whether previews can reach production | no | yes | yes | no |
| `list_github_repositories` | List GitHub repositories | yes | no | yes | yes |
| `enqueue_job` | Queue a background job | no | no | no | yes |
| `list_jobs` | List background jobs | yes | no | yes | no |
| `get_app_key` | Show the status of a production key | yes | no | yes | no |
| `rotate_app_key` | Rotate a production key | no | yes | no | yes |
| `connect_storage` | Connect a storage bucket | no | yes | yes | yes |
| `show_storage` | Show the storage bucket | yes | no | yes | no |
| `disconnect_storage` | Disconnect the storage bucket | no | yes | yes | no |
| `storage_policy` | Show the storage key's policy | yes | no | yes | no |
| `create_project` | Create a project | no | no | yes | yes |
| `import_from_vercel` | Import a project from Vercel | no | yes | yes | yes |
| `list_projects` | List projects | yes | no | yes | yes |
| `get_project` | Show a project | yes | no | yes | yes |
| `update_project` | Change a project's settings | no | yes | yes | yes |
| `delete_project` | Delete a project | no | yes | yes | no |
| `stop_project` | Stop a project | no | yes | yes | yes |
| `start_project` | Start a stopped project | no | no | yes | yes |
| `deploy` | Deploy a branch | no | no | no | yes |
| `list_deployments` | List deployments | yes | no | yes | yes |
| `get_build_log` | Read a build log | yes | no | yes | yes |
| `promote_deployment` | Promote a deployment to production | no | yes | yes | yes |
| `rollback` | Roll back production | no | yes | no | yes |
| `remove_preview` | Remove a preview | no | yes | yes | no |
| `list_env` | List environment variables | yes | no | yes | no |
| `set_env` | Set an environment variable | no | yes | no | yes |
| `unset_env` | Remove an environment variable | no | yes | yes | yes |
| `pull_env` | Pull environment variables | no | yes | yes | no |
| `copy_env_from` | Copy variables from another project | no | yes | no | yes |
| `export_env` | Email encrypted environment variables | no | yes | no | yes |
| `add_domain` | Add a custom domain | no | no | yes | yes |
| `list_domains` | List custom domains | yes | no | yes | no |
| `remove_domain` | Remove a custom domain | no | yes | yes | yes |
| `create_bypass_token` | Create a preview bypass token | no | yes | no | no |
| `list_bypass_tokens` | List preview bypass tokens | yes | no | yes | no |
| `revoke_bypass_token` | Revoke a preview bypass token | no | yes | yes | no |
| `get_logs` | Read app logs | yes | no | yes | yes |
| `get_whole_log` | Get links to the whole log | no | no | yes | yes |
| `run_command` | Run a one-off command | no | yes | no | yes |
| `get_run` | Show a command's run | yes | no | yes | yes |
| `get_metrics` | Read app metrics | yes | no | yes | no |
| `get_full_metrics` | Get links to the full metrics | no | no | yes | yes |
| `get_uptime` | Read production uptime | yes | no | yes | no |
| `whoami` | Show who is signed in | yes | no | yes | no |
| `add_member` | Add a team member | no | yes | yes | no |
| `list_members` | List team members | yes | no | yes | no |
| `remove_member` | Remove a team member | no | yes | yes | no |
| `connect_server` | Connect a server over SSH | no | yes | no | yes |
| `get_install_script` | Get a server's install script | no | yes | yes | no |
| `install_server` | Install Weft on a server | no | no | no | yes |
| `list_servers` | List servers | yes | no | yes | no |
| `diagnose_server` | Diagnose a server | yes | no | yes | no |
| `remove_server` | Remove a server | no | yes | yes | yes |
| `drain_server` | Drain a server | no | yes | yes | yes |
| `undrain_server` | Stop draining a server | no | no | yes | yes |
| `rotate_server_key` | Rotate a server's SSH key | no | yes | no | yes |
| `revoke_server_key` | Revoke a server's SSH key | no | yes | yes | yes |
| `create_token` | Create an agent token | no | yes | no | no |
| `list_tokens` | List tokens | yes | no | yes | no |
| `revoke_token` | Revoke a token | no | yes | yes | no |
| `list_alert_addresses` | List alert email addresses | yes | no | yes | no |
| `add_alert_address` | Add an alert email address | no | yes | no | yes |
| `remove_alert_address` | Remove an alert email address | no | yes | yes | no |
| `get_alert_settings` | Show uptime alert settings | yes | no | yes | no |
| `update_alert_settings` | Change uptime alert settings | no | yes | yes | no |
| `list_webhooks` | List webhooks | yes | no | yes | no |
| `create_webhook` | Create a webhook | no | yes | no | yes |
| `get_webhook` | Show a webhook | yes | no | yes | no |
| `update_webhook` | Change a webhook | no | yes | yes | yes |
| `delete_webhook` | Delete a webhook | no | yes | yes | no |
| `rotate_webhook_secret` | Rotate a webhook's signing secret | no | yes | no | no |
| `test_webhook` | Send a test webhook | no | no | no | yes |
| `list_webhook_deliveries` | List a webhook's deliveries | yes | no | yes | no |
| `vercel_savings` | Estimate savings over Vercel | yes | no | yes | no |
| `vercel_json_check` | Check a vercel.json file | yes | no | yes | no |
| `vps_size` | Recommend a server size | yes | no | yes | no |
| `nextjs_dockerfile` | Write a Next.js Dockerfile | yes | no | yes | no |
| `domain_check` | Check a domain's DNS | yes | no | yes | no |
