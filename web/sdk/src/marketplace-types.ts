// Marketplace services on the wire (decision 0214): curated templates, Self-Hosted Neon, BYO-S3 backup.

import type { Redeploy } from "./env-types.ts";

/** `MarketplaceCatalogItem`: one catalog template as listed. */
export interface MarketplaceCatalogItem {
  readonly id: string;
  readonly name: string;
  readonly summary: string;
  readonly category: string;
  readonly category_label: string;
  readonly status: string;
  readonly exports: readonly string[];
  readonly backup_byo_s3: boolean;
  readonly backup_scheduled: boolean;
  readonly backup_restore: boolean;
  readonly recommended: boolean;
  /** The memory a service of it takes; left out for an app that has no template yet. */
  readonly memory_mb?: number;
  /** What of yours a backup of it has in it, where that is worth knowing before one is set up. */
  readonly backup_holds?: string;
}

/** `MarketplaceServiceView`: a provisioned service as shown. */
export interface MarketplaceService {
  readonly id: string;
  readonly name: string;
  readonly template: string;
  readonly status: string;
  readonly server: string | null;
  /** When that server last called, while it is offline: `status` is what it last was, and nothing is known since. */
  readonly server_silent_since?: number;
  readonly port: number | null;
  readonly projects: readonly string[];
  readonly has_backup_config: boolean;
  /** The bucket its backups go to. */
  readonly backup_bucket?: string;
  /** Whether that is the team's own bucket, opened with the key the team has for it. */
  readonly own_bucket?: boolean;
  /** Whether the team has another bucket than that one now, or none: nothing is backed up until a bucket is chosen again. */
  readonly bucket_changed?: boolean;
  /** The cron it is backed up on. Without one it is backed up only when asked. */
  readonly backup_schedule?: string;
  /** What of yours its backups have in them, as its template in the catalog says it. */
  readonly backup_holds?: string;
  /** The `https://` address people open it at. Left out for a service that is not opened in a browser. */
  readonly address?: string;
  /** Whether its template has a newer image, which opens the data the service has. */
  readonly newer_image?: boolean;
  readonly detail: string | null;
}

/** `MarketplaceRewired`: what linking or unlinking a project did, or in a dry run would do. */
export interface MarketplaceRewired {
  readonly service: MarketplaceService;
  readonly project: string;
  /** The project's environments whose variables are not as they were. */
  readonly environments: readonly string[];
  readonly dry_run?: boolean;
  readonly redeploys?: readonly Redeploy[];
  /** What still runs on the old values, each with why and what to do. */
  readonly kept?: readonly string[];
}

/** `MarketplaceServiceDeleted`: what deleting a service did, or in a dry run would do. */
export interface MarketplaceServiceDeleted {
  readonly service: string;
  /** Not while its last backup is under way, nor where there is no such service. */
  readonly deleted: boolean;
  /** The backup made first: the service is deleted once that is complete, and stays if it fails. A dry run begins none. */
  readonly last_backup?: { readonly id?: string; readonly bucket: string; readonly object?: string };
  /** What is lost with it, where `without_backup` was said and something is. */
  readonly loses?: string;
  /** The projects whose variables it took away, and in which environments. */
  readonly projects?: readonly { readonly project: string; readonly environments: readonly string[] }[];
  readonly dry_run?: boolean;
  readonly redeploys?: readonly Redeploy[];
  readonly kept?: readonly string[];
}

/** `MarketplaceBackupView`: one backup, `service_name` another service's where that one was deleted and this may take it. */
export interface MarketplaceBackup {
  readonly id: string;
  readonly service: string;
  readonly service_name: string;
  readonly bucket: string;
  readonly object_key: string;
  readonly status: string;
  readonly bytes: number | null;
  readonly created_at: number;
  readonly finished_at: number | null;
  readonly detail: string | null;
}

/** What marketplace operations answer, by operation id: part of `Outputs` (`types.ts`). */
export interface MarketplaceAnswers {
  "marketplace.catalog": readonly MarketplaceCatalogItem[];
  "marketplace.list": readonly MarketplaceService[];
  "marketplace.show": MarketplaceService;
  "marketplace.provision": MarketplaceService;
  "marketplace.delete": MarketplaceServiceDeleted;
  "marketplace.link": MarketplaceRewired;
  "marketplace.unlink": MarketplaceRewired;
  "marketplace.backup_config": MarketplaceService;
  "marketplace.backup": MarketplaceBackup;
  "marketplace.backups": readonly MarketplaceBackup[];
  "marketplace.restore": MarketplaceBackup;
}
