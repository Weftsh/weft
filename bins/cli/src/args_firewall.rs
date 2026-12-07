//! `weft firewall`: the addresses a project refuses or lets in alone, how many requests each may send, and
//! Cloudflare in front of its custom domains.

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum FirewallCommand {
    /// Show the addresses a project refuses or lets in alone, and its rate limit
    Show {
        /// The project's name
        project: String,
    },
    /// Refuse an address or a range, whatever lets it in
    Block {
        /// The project's name
        project: String,
        /// An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32)
        range: String,
    },
    /// Let an address or a range in; once any is, every address no allow rule covers is refused
    Allow {
        /// The project's name
        project: String,
        /// An address (203.0.113.7) or a range (198.51.100.0/24, 2001:db8::/32)
        range: String,
    },
    /// Take away the rule for an address or a range
    Remove {
        /// The project's name
        project: String,
        /// The address or range, as `weft firewall show` lists it
        range: String,
    },
    /// Hold each address to a number of requests in a window, or `off`
    Limit {
        /// The project's name
        project: String,
        /// How many requests each address may send in the window (1 to 1000000), or off
        requests: String,
        /// The window, in seconds, 1 to 86400 [default: 60]
        #[arg(long)]
        per: Option<String>,
    },
    /// Put Cloudflare in front of the project's custom domains: they answer Cloudflare alone, which is believed
    /// about who each visitor is
    Cloudflare {
        /// The project's name
        project: String,
        /// on or off
        state: String,
    },
}
