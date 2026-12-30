// The team's servers and the cloud accounts Weft makes them in, on the wire: each server as `weft servers list` shows
// it, its SSH key, connecting and installing it, draining it (decision 0071), cloud accounts (decision 0023) and the
// edge address on them (decision 0086).
// Kept apart from `types.ts` so each file holds one part of the API.

import type { Domain } from "./domain-types.ts";
import type { Timeline } from "./timeline-types.ts";

/** `ServerView`: `status` is `online`, `offline`, `not installed`, `provisioning`, `draining` or `removed`. */
export interface Server {
  readonly id: string;
  /** `-` until its agent has called. */
  readonly agent_version: string;
  /** The release its router runs, as its agent last said: another than its agent's while it has not moved with it. */
  readonly router_version?: string;
  readonly status: string;
  readonly host?: string;
  readonly first_seen: number;
  readonly last_seen: number;
  readonly memory_mb?: number;
  /** Its public address, as its agent last said: where DNS points the names of its apps. */
  readonly address?: string;
  readonly reserved_mb: number;
  /** Left out when there are none, as `labels` is. */
  readonly apps?: readonly string[];
  /** `prod`, `preview`, `build`; left out until its agent has called. */
  readonly labels?: readonly string[];
  /** For a server connected over SSH and not installed yet: the command that adds Weft's key to it. */
  readonly add_key?: string;
  /** For as long as `add_key` is there: the command that installs Weft over a person's own SSH. It holds no key. */
  readonly install_command?: string;
  /** For a server connected over SSH: whether Weft holds a key for it (decision 0070). Absent for one made in a cloud. */
  readonly ssh_key?: "held" | "revoked";
  /** While Weft holds that key: whether the team wants it kept. Left out when it holds none. */
  readonly keeps_ssh_key?: boolean;
  /** The moves under way onto it or off it, oldest first (decision 0071); a booked one's room is in `reserved_mb`. */
  readonly moving?: readonly Move[];
  /** The custom domains it still forwards after a production moved off it, each with the record that ends that. */
  readonly forwards?: readonly Domain[];
  /** How many of its apps are in each state, as it said in the last three minutes (decision 0097). */
  readonly states?: States;
  /** Whether its agent runs marketplace services; left out where it does not, or has not called. */
  readonly runs_services?: boolean;
  /** What its apps leave free and how many more fit there, for an active server of known size. */
  readonly room?: RoomLeft;
  /** A live multi-step timeline while the server is being made or installed (decision 0224). */
  readonly timeline?: Timeline;
  /**
   * Server Hygiene & Patch Status as the agent last reported (decision 0212).
   * You own your server's security; informational posture, not managed security.
   */
  readonly hygiene?: Hygiene;
}

/** `HygieneView`: Server Hygiene & Patch Status on a server (decision 0212). */
export interface Hygiene {
  readonly checked_at: number;
  /** `attention`, `ok` (every check it rests on was answered, and answered well) or `unknown`. */
  readonly standing: string;
  /** The checks nobody could read, by the name of their field here; left out when there are none. */
  readonly unknown?: readonly string[];
  /** The report in one line: what needs attention, then what is not known. */
  readonly summary: string;
  readonly security_updates_pending?: number;
  readonly updates_pending?: number;
  readonly reboot_required: boolean;
  /** `active`, `inactive`, or `unknown`. */
  readonly unattended_upgrades: string;
  /** `true` when SSH password authentication is enabled. */
  readonly ssh_password_auth?: boolean;
  /** Whether Weft's guard blocks SSH guessing; left out by a server that has not said so in the five minutes before. */
  readonly ssh_guard?: SshGuard;
  /** Whether a firewall is configured, by its files; not whether its rules are loaded. */
  readonly firewall_active?: boolean;
  readonly tls_cert_expires_in_days?: number;
  /** How full its disk is; left out by an older agent, or one that could not read it. */
  readonly disk?: DiskUse;
  readonly agent_version?: string;
  readonly runtime_version?: string;
  readonly target_version?: string;
  readonly version_drift: boolean;
  readonly cve_summary?: CveSummary;
}

/**
 * `SshGuardView`: whether Weft's guard blocks SSH guessing on a server, and for how many addresses; which ones is never
 * sent. Another guard, such as fail2ban, is not looked for: `on: false` does not say that nothing blocks it.
 */
export interface SshGuard {
  readonly on: boolean;
  /** How many addresses were blocked when the server reported, an IPv6 /64 counted as one. */
  readonly blocked: number;
}

/** `DiskUseView`: how full the disk a server's data folder is on is, in whole percents. */
export interface DiskUse {
  readonly space_used_percent: number;
  /** Left out on a filesystem that counts no inodes. */
  readonly files_used_percent?: number;
  /** The percent of its space the agent keeps free (`WEFT_DISK_FLOOR`, decision 0185). */
  readonly keeps_free_percent: number;
}

/** Optional informational CVE summary (OSV / Trivy / …). Never blocks a deploy. */
export interface CveSummary {
  readonly source: string;
  readonly findings: number;
  readonly note?: string;
}

/** `StatesView`: how many of a server's apps run, idle, sleep, wake or were stopped for filling its disk; a state none is
 * in is left out. */
export interface States {
  readonly running?: number;
  readonly idle?: number;
  readonly frozen?: number;
  readonly waking?: number;
  /** Stopped by the server for filling its disk (decision 0185). */
  readonly stopped?: number;
}

/** `RoomView`: how much is free, and how many more apps at Weft's own figures fit, of the kinds the server takes. */
export interface RoomLeft {
  /** Productions of 512 MB each. */
  readonly productions: number;
  /** A project's previews, all its branches together, at 256 MB for each project. */
  readonly previews: number;
  /** What its apps leave free. Absent only from a control plane from before it said so. */
  readonly free_mb?: number;
  /** Whether its agent holds an app to the memory its project says, so that one set to less than 256 MB fits. */
  readonly takes_memory?: boolean;
}

/** `MoveView`: one app's move between two of the team's servers (decision 0071). */
export interface Move {
  readonly id: string;
  /** `shop`, or `shop previews`. */
  readonly app: string;
  readonly from: string;
  readonly to: string;
  readonly phase: "booked" | "staged" | "switched" | "started" | "done" | "cancelled";
}

/** `ServerDrained`: the server takes no new apps, and its apps move off it one at a time. */
export interface ServerDrained {
  readonly id: string;
  readonly apps: number;
  /** The move the drain began; none when it runs no apps, or one is moving already. */
  readonly moving?: Move;
  /** The moving production's custom domains reached by address, each with the record to change by hand. */
  readonly repoint?: readonly Domain[];
  /** The marketplace services on it, by name, which stay there and go on running; left out when there are none. */
  readonly services?: readonly string[];
}

/** `ServerUndrained`: the server takes apps again; the move under way off it goes on to its end. */
export interface ServerUndrained {
  readonly id: string;
  /** Whether it was draining; if not, nothing changed. */
  readonly was_draining: boolean;
  /** The move off it still under way, which goes on to its end. */
  readonly moving?: Move;
}

/** `KeyRotated`: Weft holds a new key, and the server lets it in. */
export interface KeyRotated {
  readonly id: string;
  readonly public_key: string;
  /** When Weft held no key to put the new one on with: the command that adds it, to run by hand. */
  readonly add_key?: string;
  /** When the old key could not be taken off: why, then on its own line the key to remove by hand. */
  readonly left?: string;
}

/** `BucketKeyHeld`: the key of the team's bucket a server that left was handed, which still opens it (decision 0063). */
export interface BucketKeyHeld {
  readonly bucket: string;
  readonly access_key_id: string;
  /** What to do about it, for a person to read. */
  readonly advice: string;
}

/** `KeyRevoked`: Weft holds no key for the server now. */
export interface KeyRevoked {
  readonly id: string;
  readonly taken_off: boolean;
  /** When the key could not be taken off: why, then on its own line the key to remove by hand. */
  readonly left?: string;
}

/** `ServerDiagnosis`: what Weft knows of a server, for support (decision 0081). The dashboard saves the whole answer
 * as it came and reads only these. */
export interface ServerDiagnosis {
  readonly made_at: number;
  readonly control_plane: string;
  readonly server: Server;
}

/** `ServerConnected` */
export interface ServerConnected {
  readonly id: string;
  /** `user@host:port` */
  readonly ssh: string;
  readonly public_key: string;
  readonly add_key: string;
  readonly install: string;
}

/** `ServerInstalled` */
export interface ServerInstalled {
  readonly id: string;
  readonly system: string;
  readonly arch: string;
  readonly warnings?: readonly string[];
  readonly log: string;
  /** Whether Weft keeps its SSH key to it. When it does not, the key goes once the server's agent has called in. */
  readonly keeps_ssh_key?: boolean;
}

/** `CloudView`: a connected cloud account, never its token. `scaling` is `on`, `dry-run` or `off`. */
export interface Cloud {
  readonly provider: string;
  readonly region: string;
  readonly max_servers: number;
  readonly servers: readonly string[];
  readonly scaling: string;
  /** What one server costs a month, in cents of `currency`; absent when the provider did not say (decision 0073). */
  readonly price_cents?: number;
  readonly currency?: string;
  /**
   * What the account costs a month at most, in words: `€22.55`. The servers it runs, at what each costs, and one of
   * `size` for each more its limit allows; absent where one of those prices is not known.
   */
  readonly most_a_month?: string;
  /** `room`, `near` (one server short of its limit) or `at-limit`. */
  readonly headroom: string;
  /** What one click raises the limit to; absent at the largest limit. */
  readonly raise_to?: number;
  /** What the account costs a month at most once raised to `raise_to`, in words. */
  readonly raised_a_month?: string;
  /** Why its apps stay where they are, at its limit with a server nearly empty: a sentence each (decision 0254). */
  readonly stays?: readonly string[];
  /** The size of the servers Weft makes there, as the provider names it: the one picked, or the one Weft picks. */
  readonly size?: string;
  /**
   * Tags every DigitalOcean droplet Weft makes for this team carries (`weft` and `weft-team-<slug>`), for Managed
   * Postgres, Redis/Valkey and Cloud Firewall trusted sources; absent for other providers.
   */
  readonly firewall_tags?: readonly string[];
}

/** `SizeView`: one size a provider offers in a region. */
export interface CloudSize {
  /** The provider's name for it: `s-2vcpu-4gb`, `cx32`. */
  readonly size: string;
  readonly vcpus: number;
  /** Memory, in megabytes. */
  readonly memory_mb: number;
  /** Disk, in gigabytes. */
  readonly disk_gb: number;
  /** What one server of it costs a month there, in cents of `currency`; absent when the provider did not say. */
  readonly price_cents?: number;
  readonly currency?: string;
  /** Whether it is the size Weft picks when none is picked. */
  readonly default: boolean;
}

/** `SizesView`: the sizes a provider offers in a region, smallest first. */
export interface CloudSizes {
  readonly provider: string;
  readonly region: string;
  /** The size Weft picks when none is picked. */
  readonly default: string;
  /** The account's size, when the team has an account with the provider in this region. */
  readonly current?: string;
  readonly sizes: readonly CloudSize[];
}

/** `CloudServerCreated`: a server made in a connected account; it installs Weft as it first boots. */
export interface CloudServerMade {
  readonly id: string;
  readonly provider: string;
  readonly region: string;
  readonly machine: string;
  readonly ipv4?: string;
}

/** `EdgeView`: the team's edge (decision 0086), one permanent address every app answers at in `cloud`, with automatic failover standby once a second server joins. */
export interface Edge {
  readonly cloud: string;
  readonly address: string;
  /** The server it is routed to; absent while no server of the account can hold it. */
  readonly holder?: string;
  /** The server that takes it when the holder stops. */
  readonly standby?: string;
  readonly since: number;
  /** When it was turned off: names point at their servers again from the next pass over them. */
  readonly ending?: number;
  /** When the address is given back to the provider: absent until the last of Weft's names has left it. */
  readonly given_back_at?: number;
  /** `edge.disable`'s: each custom domain whose A record may still be the address, with the record it needs now. */
  readonly repoint?: readonly Domain[];
}
