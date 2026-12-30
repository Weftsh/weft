//! `weft servers` and `weft clouds`: the servers apps run on, and the cloud accounts Weft makes them in.

use std::fmt::Write as _;

use clap::{Args, Subcommand};

/// `weft agents`: the operator's alone.
#[derive(Debug, Clone, Copy, Subcommand)]
pub enum AgentsCommand {
    /// Where the rollout of the control plane's release to every server's agent stands, stage by stage
    Rollout,
    /// The kill switch: no server takes the release from now on, and those that took it go back
    Halt,
}

#[derive(Debug, Subcommand)]
pub enum ServersCommand {
    /// List the servers whose agents have connected, and whether each is online
    List,
    /// Bundle what Weft knows of a server for support: its agent's health, the apps on it and what is moving, where
    /// the team's builds are kept, and the recent activity that names it; nothing secret
    Diagnose {
        /// The server's id, from `weft servers list`
        id: String,
    },
    /// Connect a server over SSH: Weft makes it a key of its own and says how to add it
    Connect {
        /// The server's host name or IP address
        host: String,
        /// The user to connect as [default: root]
        #[arg(long)]
        user: Option<String>,
        /// The SSH port [default: 22]
        #[arg(long)]
        port: Option<String>,
        /// Weft keeps its SSH key to the server. Left out, Weft takes the key off again once the server's agent has
        /// called in after the install
        #[arg(long)]
        keep_key: bool,
    },
    /// Print the script that installs Weft on a connected server, to pipe into a root shell there
    InstallScript {
        /// The server's id, from `weft servers connect`
        id: String,
    },
    /// Install Weft on a connected server over SSH: check it first, then install the agent and router
    Install {
        /// The server's id, from `weft servers connect`
        id: String,
        /// Sign in once with a password to add Weft's key, which Weft never keeps: read from WEFT_SSH_PASSWORD or
        /// one piped line, never an argument
        #[arg(long)]
        password: bool,
        /// Weft keeps its SSH key to the server from now on. Left out, the choice made earlier stands: `weft servers
        /// revoke-key` is the way to give a kept key up
        #[arg(long)]
        keep_key: bool,
    },
    /// Replace the SSH key Weft holds for a server: the new one goes on and is checked before the old one comes
    /// off, so Weft is never locked out; after a revoke, says how to add the new one by hand
    RotateKey {
        /// The server's id, from `weft servers list`
        id: String,
    },
    /// Forget the SSH key Weft holds for a server and take it off the server; its agent carries on over its own
    /// connection, and a server Weft cannot reach has the key forgotten all the same
    RevokeKey {
        /// The server's id, from `weft servers list`
        id: String,
    },
    /// Create a server in a connected cloud account; it installs Weft on its first boot
    Create {
        /// digitalocean, hetzner or vultr
        provider: String,
    },
    /// Set what a server takes: prod, preview and build apps, or some of them
    Label {
        /// The server's id, from `weft servers list`
        id: String,
        /// prod, preview or build, comma separated
        labels: String,
    },
    /// Send the log lines of Weft's own agent and router on a server to whoever runs the control plane, or stop
    ///
    /// They go to the PostHog project of whoever runs it. Never the logs of your apps. Every server is off until this
    /// turns it on.
    WeftLogs {
        /// The server's id, from `weft servers list`
        id: String,
        /// on or off
        weft_logs: String,
    },
    /// Destroy a server Weft created in a cloud account: refused while apps run on it or a marketplace service is on it
    Destroy {
        /// The server's id, from `weft servers list`
        id: String,
    },
    /// Drain a server: it takes no new apps, and its apps move to the team's other servers one at a time, with no
    /// request failing; the marketplace services on it stay there and go on running; refused when an app was deployed
    /// from a folder and the team's bucket does not hold its build, when its next app fits on no other server, or when
    /// one is moving onto it
    Drain {
        /// The server's id, from `weft servers list`
        id: String,
    },
    /// Stop draining a server: it takes apps again; the move under way off it goes on to its end, nothing more
    /// moves off it, and the apps already moved stay moved
    Undrain {
        /// The server's id, from `weft servers list`
        id: String,
    },
    /// Remove a server Weft did not make: refused while apps run on it or a marketplace service is on it; Weft takes
    /// itself off it over SSH, forgets its key and answers its agent no more
    Remove {
        /// The server's id, from `weft servers list`
        id: String,
    },
}

/// What token to make for each provider's account, the narrowest it allows (decision 0171), under `--help`.
fn tokens_to_make() -> String {
    let mut help = String::from("The token to make, the narrowest each provider allows:");
    for kind in weft_domain::CloudKind::ALL {
        let _ = write!(help, "\n  {}: {}", kind.as_str(), kind.token_needs());
    }
    help
}

#[derive(Debug, Subcommand)]
pub enum CloudsCommand {
    /// Connect an account: the token comes from the provider's own variable (DIGITALOCEAN_TOKEN, HCLOUD_TOKEN,
    /// VULTR_API_KEY) or is piped in, never a flag
    #[command(after_help = tokens_to_make())]
    Connect {
        /// digitalocean, hetzner or vultr
        provider: String,
        /// Where to create servers, as the provider names it (fra1, nbg1, ams), checked with the provider
        #[arg(long)]
        region: String,
        /// The most servers Weft may run in the account
        #[arg(long)]
        max_servers: String,
        /// The size of the servers Weft makes there, as the provider names it (`weft clouds sizes` lists them)
        /// [default: 2 vCPUs and about 4 GB, or the size the account already has]
        #[arg(long)]
        size: Option<String>,
        /// Connect again with a token that does not see the servers Weft made: they are gone, or yours to remove at the
        /// provider
        #[arg(long)]
        leave_servers: bool,
    },
    /// List the connected accounts and the servers Weft made in each
    List,
    /// Forget an account's token, once Weft runs no servers in it
    Disconnect {
        /// digitalocean, hetzner or vultr
        provider: String,
    },
    /// Set how the autoscaler treats an account: on, dry-run (only says what it would do) or off
    Scaling {
        /// digitalocean, hetzner or vultr
        provider: String,
        /// on, dry-run or off
        mode: String,
    },
    /// Set the size of the servers Weft makes in an account from now on, as the provider names it; empty goes
    /// back to the size Weft picks
    Size {
        /// digitalocean, hetzner or vultr
        provider: String,
        /// The size, as the provider names it (s-4vcpu-8gb, cx32, vc2-4c-8gb); "" for the size Weft picks
        size: String,
    },
    /// List the sizes a connected account's provider offers in its region, with vCPUs, memory, disk and price
    Sizes {
        /// digitalocean, hetzner or vultr
        provider: String,
    },
    /// List the sizes a provider offers in a region, with the account's token, before it is connected
    SizesFor {
        /// digitalocean, hetzner or vultr
        provider: String,
        /// Where to create servers, as the provider names it (fra1, nbg1, ams)
        #[arg(long)]
        region: String,
    },
    /// Set the most servers Weft may run in an account, never below those it runs there, and say what that costs
    /// a month at most
    Limit {
        /// digitalocean, hetzner or vultr
        provider: String,
        /// The most servers Weft may run in the account
        max_servers: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum StorageCommand {
    /// Connect the team's own S3-compatible bucket (AWS S3, DigitalOcean Spaces, Cloudflare R2, Backblaze B2,
    /// MinIO). A write, read and delete test runs first. The secret comes from AWS_SECRET_ACCESS_KEY or is piped
    /// in, never a flag
    Connect {
        /// The bucket's S3 endpoint, such as https://s3.eu-central-1.amazonaws.com
        #[arg(long)]
        endpoint: String,
        /// The bucket's region, such as eu-central-1, fra1, or auto for R2
        #[arg(long)]
        region: String,
        /// The bucket's name
        #[arg(long)]
        bucket: String,
        /// Where in the bucket Weft keeps its objects [default: weft]; "" for the bucket's root
        #[arg(long)]
        prefix: Option<String>,
        /// The access key's id
        #[arg(long)]
        access_key_id: String,
    },
    /// Show the team's bucket, never its secret
    Show,
    /// Forget the team's bucket: servers keep new objects on disk, and what is in the bucket stays there
    Disconnect,
    /// Print the least-privilege policy for the key Weft is given: write, read, delete and list under the prefix,
    /// and nothing else
    Policy {
        /// The bucket's name
        #[arg(long)]
        bucket: String,
        /// Where in the bucket Weft keeps its objects [default: weft]; "" for the bucket's root
        #[arg(long)]
        prefix: Option<String>,
    },
}

/// `weft edge`: shows edge mode, or turns it on or off.
#[derive(Debug, Args)]
pub struct EdgeArgs {
    #[command(subcommand)]
    pub command: Option<EdgeCommand>,
}

#[derive(Debug, Subcommand)]
pub enum EdgeCommand {
    /// Turn edge mode on: an address the cloud moves between two of the team's servers there, which every app
    /// answers at, and which survives either server
    Enable {
        /// The connected account whose servers hold it: digitalocean, hetzner or vultr
        #[arg(long)]
        cloud: String,
    },
    /// Turn edge mode off: every app answers at its own server's address again, and the address is given back two
    /// minutes after Weft's names have left it. Says each custom domain whose A record may still be the address
    Disable,
}
