//! Every sealed value in the database, a page at a time by each table's primary key, and each sealed again with an
//! `UPDATE` that matches the bytes read, so the compare and the set are one statement (decision 0176). A page with a row
//! this release cannot read fails whole, unlike every other list: the operator changing the secret key is told, where a
//! value left out would be lost with the key it is still sealed under.

use weft_domain::{BucketPlace, CloudKind, EnvName, EnvTarget, ProjectId, ServerId, ServiceId, TeamId};
use weft_ports::{SealedAt, SealedKind, SealedStoreError, SealedValue, SealedValues};

use crate::connections::Connections;
use crate::{PgStores, corrupt};

fn unavailable(error: impl std::fmt::Display) -> SealedStoreError {
    SealedStoreError::Unavailable(error.to_string())
}

fn bad(table: &str, what: &dyn std::fmt::Display) -> SealedStoreError {
    unavailable(corrupt(table, what))
}

fn limit(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

async fn variables(
    pool: &Connections,
    after: Option<(&str, &str, &str)>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let (project, name, target) = after.unzip3();
    let rows: Vec<(String, String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT project, name, target, sealed FROM env_vars \
         WHERE $1::text IS NULL OR (project, name, target) > ($1, $2, $3) ORDER BY project, name, target LIMIT $4",
    )
    .bind(project)
    .bind(name)
    .bind(target)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    // ast-grep-ignore: list-read-fails-whole
    rows.into_iter()
        .map(|(project, name, target, sealed)| {
            let at = SealedAt::Variable {
                project: ProjectId::parse(&project).map_err(|e| bad("env_vars", &e))?,
                name: EnvName::parse(&name).map_err(|e| bad("env_vars", &e))?,
                target: EnvTarget::parse(&target).map_err(|e| bad("env_vars", &e))?,
            };
            Ok(SealedValue { at, sealed })
        })
        .collect()
}

async fn ssh_keys(
    pool: &Connections,
    after: Option<&str>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(
        "SELECT id, sealed_key FROM server_connections \
         WHERE sealed_key IS NOT NULL AND ($1::text IS NULL OR id > $1) ORDER BY id LIMIT $2",
    )
    .bind(after)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    // ast-grep-ignore: list-read-fails-whole
    rows.into_iter()
        .map(|(server, sealed)| {
            let at = SealedAt::SshKey {
                server: ServerId::parse(&server).map_err(|e| bad("server_connections", &e))?,
            };
            Ok(SealedValue { at, sealed })
        })
        .collect()
}

async fn cloud_tokens(
    pool: &Connections,
    after: Option<(&str, &str)>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let (team, provider) = after.unzip();
    let rows: Vec<(String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT team, provider, sealed_token FROM team_cloud_accounts \
         WHERE $1::text IS NULL OR (team, provider) > ($1, $2) ORDER BY team, provider LIMIT $3",
    )
    .bind(team)
    .bind(provider)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    // ast-grep-ignore: list-read-fails-whole
    rows.into_iter()
        .map(|(team, provider, sealed)| {
            let at = SealedAt::CloudToken {
                team: TeamId::parse(&team).map_err(|e| bad("team_cloud_accounts", &e))?,
                kind: CloudKind::parse(&provider).map_err(|e| bad("team_cloud_accounts", &e))?,
            };
            Ok(SealedValue { at, sealed })
        })
        .collect()
}

type BucketRow = (String, String, String, String, String, String, Vec<u8>);

async fn bucket_secrets(
    pool: &Connections,
    after: Option<&str>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let rows: Vec<BucketRow> = sqlx::query_as(
        "SELECT team, endpoint, region, bucket, prefix, access_key, sealed_secret FROM storage_connections \
         WHERE $1::text IS NULL OR team > $1 ORDER BY team LIMIT $2",
    )
    .bind(after)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    // ast-grep-ignore: list-read-fails-whole
    rows.into_iter()
        .map(|(team, endpoint, region, bucket, prefix, access_key, sealed)| {
            let place = BucketPlace::parse(&endpoint, &region, &bucket, Some(&prefix))
                .map_err(|e| bad("storage_connections", &e))?;
            let at = SealedAt::BucketSecret {
                team: TeamId::parse(&team).map_err(|e| bad("storage_connections", &e))?,
                place,
                access_key,
            };
            Ok(SealedValue { at, sealed })
        })
        .collect()
}

async fn service_passwords(
    pool: &Connections,
    after: Option<&str>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let rows: Vec<(String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT id, team, sealed_password FROM marketplace_services \
         WHERE $1::text IS NULL OR id > $1 ORDER BY id LIMIT $2",
    )
    .bind(after)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    // ast-grep-ignore: list-read-fails-whole
    rows.into_iter()
        .map(|(service, team, sealed)| {
            let at = SealedAt::ServicePassword {
                service: ServiceId::parse(&service).map_err(|e| bad("marketplace_services", &e))?,
                team: TeamId::parse(&team).map_err(|e| bad("marketplace_services", &e))?,
            };
            Ok(SealedValue { at, sealed })
        })
        .collect()
}

type BackupRow = (String, String, String, String, String, String, String, Vec<u8>);

async fn backup_secrets(
    pool: &Connections,
    after: Option<&str>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let rows: Vec<BackupRow> = sqlx::query_as(
        "SELECT service, team, endpoint, region, bucket, prefix, access_key, sealed_secret \
         FROM marketplace_backup_config WHERE NOT own_bucket AND ($1::text IS NULL OR service > $1) \
         ORDER BY service LIMIT $2",
    )
    .bind(after)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    // ast-grep-ignore: list-read-fails-whole
    rows.into_iter()
        .map(|(service, team, endpoint, region, bucket, prefix, access_key, sealed)| {
            let table = "marketplace_backup_config";
            let at = SealedAt::BackupSecret {
                service: ServiceId::parse(&service).map_err(|e| bad(table, &e))?,
                team: TeamId::parse(&team).map_err(|e| bad(table, &e))?,
                place: BucketPlace::parse(&endpoint, &region, &bucket, Some(&prefix))
                    .map_err(|e| bad(table, &e))?,
                access_key,
            };
            Ok(SealedValue { at, sealed })
        })
        .collect()
}

async fn answers(
    pool: &Connections,
    after: Option<(&str, &str)>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let (scope, key) = after.unzip();
    let rows: Vec<(String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT scope, key, body FROM idempotency_keys \
         WHERE body IS NOT NULL AND ($1::text IS NULL OR (scope, key) > ($1, $2)) ORDER BY scope, key LIMIT $3",
    )
    .bind(scope)
    .bind(key)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    Ok(rows
        .into_iter()
        .map(|(scope, key, sealed)| SealedValue { at: SealedAt::Answer { scope, key }, sealed })
        .collect())
}

trait Unzip3<A, B, C> {
    fn unzip3(self) -> (Option<A>, Option<B>, Option<C>);
}

impl<A, B, C> Unzip3<A, B, C> for Option<(A, B, C)> {
    fn unzip3(self) -> (Option<A>, Option<B>, Option<C>) {
        self.map_or((None, None, None), |(a, b, c)| (Some(a), Some(b), Some(c)))
    }
}

impl SealedValues for PgStores {
    async fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        n: usize,
    ) -> Result<Vec<SealedValue>, SealedStoreError> {
        if after.is_some_and(|after| after.kind() != kind) {
            return Ok(Vec::new());
        }
        let pool = &self.pool;
        match (kind, after) {
            (SealedKind::Variables, Some(SealedAt::Variable { project, name, target })) => {
                variables(pool, Some((project.as_str(), name.as_str(), target.as_str())), n).await
            }
            (SealedKind::Variables, _) => variables(pool, None, n).await,
            (SealedKind::SshKeys, Some(SealedAt::SshKey { server })) => {
                ssh_keys(pool, Some(server.as_str()), n).await
            }
            (SealedKind::SshKeys, _) => ssh_keys(pool, None, n).await,
            (SealedKind::CloudTokens, Some(SealedAt::CloudToken { team, kind })) => {
                cloud_tokens(pool, Some((team.as_str(), kind.as_str())), n).await
            }
            (SealedKind::CloudTokens, _) => cloud_tokens(pool, None, n).await,
            (SealedKind::BucketSecrets, Some(SealedAt::BucketSecret { team, .. })) => {
                bucket_secrets(pool, Some(team.as_str()), n).await
            }
            (SealedKind::BucketSecrets, _) => bucket_secrets(pool, None, n).await,
            (SealedKind::ServicePasswords, Some(SealedAt::ServicePassword { service, .. })) => {
                service_passwords(pool, Some(service.as_str()), n).await
            }
            (SealedKind::ServicePasswords, _) => service_passwords(pool, None, n).await,
            (SealedKind::BackupSecrets, Some(SealedAt::BackupSecret { service, .. })) => {
                backup_secrets(pool, Some(service.as_str()), n).await
            }
            (SealedKind::BackupSecrets, _) => backup_secrets(pool, None, n).await,
            (SealedKind::Answers, Some(SealedAt::Answer { scope, key })) => {
                answers(pool, Some((scope, key)), n).await
            }
            (SealedKind::Answers, _) => answers(pool, None, n).await,
            (SealedKind::WebhookSecrets, Some(SealedAt::WebhookSecret { team, endpoint })) => {
                webhook_secrets(pool, Some((team.as_str(), endpoint)), n).await
            }
            (SealedKind::WebhookSecrets, _) => webhook_secrets(pool, None, n).await,
        }
    }

    async fn reseal(&self, value: &SealedValue, now: &[u8]) -> Result<bool, SealedStoreError> {
        let was = &value.sealed;
        let change = match &value.at {
            SealedAt::Variable { project, name, target } => sqlx::query(
                "UPDATE env_vars SET sealed = $5 WHERE project = $1 AND name = $2 AND target = $3 AND sealed = $4",
            )
            .bind(project.as_str())
            .bind(name.as_str())
            .bind(target.as_str())
            .bind(was)
            .bind(now),
            SealedAt::SshKey { server } => {
                sqlx::query("UPDATE server_connections SET sealed_key = $3 WHERE id = $1 AND sealed_key = $2")
                    .bind(server.as_str())
                    .bind(was)
                    .bind(now)
            }
            SealedAt::CloudToken { team, kind } => sqlx::query(
                "UPDATE team_cloud_accounts SET sealed_token = $4 WHERE team = $1 AND provider = $2 AND sealed_token = $3",
            )
            .bind(team.as_str())
            .bind(kind.as_str())
            .bind(was)
            .bind(now),
            SealedAt::BucketSecret { team, .. } => {
                sqlx::query("UPDATE storage_connections SET sealed_secret = $3 WHERE team = $1 AND sealed_secret = $2")
                    .bind(team.as_str())
                    .bind(was)
                    .bind(now)
            }
            SealedAt::ServicePassword { service, team } => sqlx::query(
                "UPDATE marketplace_services SET sealed_password = $3 \
                 WHERE id = $1 AND sealed_password = $2 AND team = $4",
            )
            .bind(service.as_str())
            .bind(was)
            .bind(now)
            .bind(team.as_str()),
            SealedAt::BackupSecret { service, team, .. } => sqlx::query(
                "UPDATE marketplace_backup_config SET sealed_secret = $3 \
                 WHERE service = $1 AND sealed_secret = $2 AND team = $4",
            )
            .bind(service.as_str())
            .bind(was)
            .bind(now)
            .bind(team.as_str()),
            SealedAt::Answer { scope, key } => {
                sqlx::query("UPDATE idempotency_keys SET body = $4 WHERE scope = $1 AND key = $2 AND body = $3")
                    .bind(scope)
                    .bind(key)
                    .bind(was)
                    .bind(now)
            }
            SealedAt::WebhookSecret { team, endpoint } => {
                sqlx::query(
                    "UPDATE webhook_endpoints SET sealed_secret = $4 \
                     WHERE team = $1 AND id = $2 AND sealed_secret = $3",
                )
                .bind(team.as_str())
                .bind(endpoint)
                .bind(was)
                .bind(now)
            }
        };
        let done = change.execute(&self.pool).await;
        Ok(done.map_err(unavailable)?.rows_affected() == 1)
    }
}

async fn webhook_secrets(
    pool: &Connections,
    after: Option<(&str, &str)>,
    n: usize,
) -> Result<Vec<SealedValue>, SealedStoreError> {
    let (team, id) = after.unzip();
    let rows: Vec<(String, String, Vec<u8>)> = sqlx::query_as(
        "SELECT team, id, sealed_secret FROM webhook_endpoints \
         WHERE $1::text IS NULL OR (team, id) > ($1, $2) ORDER BY team, id LIMIT $3",
    )
    .bind(team)
    .bind(id)
    .bind(limit(n))
    .fetch_all(pool)
    .await
    .map_err(unavailable)?;
    // ast-grep-ignore: list-read-fails-whole
    rows.into_iter()
        .map(|(team, endpoint, sealed)| {
            let at = SealedAt::WebhookSecret {
                team: TeamId::parse(&team).map_err(|e| bad("webhook_endpoints", &e))?,
                endpoint,
            };
            Ok(SealedValue { at, sealed })
        })
        .collect()
}
