Feature: Marketplace catalog, Self-Hosted Neon, and BYO-S3 backup
  A team browses curated marketplace templates. Everything in the catalog, Self-Hosted Neon too, is Coming soon until a
  server can run it, and cannot be provisioned before (decision 0214). Weft is open-code / source-available under
  FSL-1.1-ALv2.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: Catalog lists Self-Hosted Neon and Svix as Coming Soon
    When I run `weft marketplace catalog`
    Then it prints "neon — Self-Hosted Neon"
    And it prints "coming_soon"
    And it prints "svix"
    And it does not print "available"

  Scenario: Coming Soon templates including Neon cannot be provisioned
    When I run `weft marketplace provision neon shop-db`
    Then it fails with "coming soon"
    When I run `weft marketplace provision svix hooks`
    Then it fails with "coming soon"
    When I run `weft marketplace provision neon shop-db --server srv_1`
    Then it fails with "coming soon"

  Scenario: A service says which server it runs on, and since when nothing is known of it while that is offline
    Given the service "shop-db" runs on "srv_db", whose agent last called at "1970-01-01 00:01 UTC"
    When I run `weft marketplace show shop-db`
    Then it prints "shop-db (neon) is running on srv_db."
    When 5 minutes pass
    And I run `weft marketplace show shop-db`
    Then it prints "is running on srv_db (offline: nothing is known of it since 1970-01-01 00:01 UTC)."
    When I run `weft marketplace list`
    Then it prints "running on srv_db (offline: nothing is known of it since 1970-01-01 00:01 UTC)"

  Scenario: A service that is stopped says why
    Given "srv_db" stopped the service "shop-db", as "it was filling its server's disk. Its data is kept."
    When I run `weft marketplace show shop-db`
    Then it prints "shop-db (neon) is stopped on srv_db"
    And it prints "it was filling its server's disk. Its data is kept."

  Scenario: A project is not linked to a second service on a port it already reaches another one by
    Given the services "shop-db" and "other-db" run on "srv_db"
    And I ran `weft marketplace link shop-db shop`
    And I ran `weft env unset shop DATABASE_URL`
    When I run `weft marketplace link other-db shop --dry-run`
    Then it fails with "shop reaches shop-db on port 5432 in production already"
    When I run `weft marketplace link other-db shop`
    Then it fails with "unlink that one first with `weft marketplace unlink shop-db shop`"
    When I run `weft env list shop`
    Then it does not print "DATABASE_URL"
    When I run `weft marketplace link other-db shop --environment preview`
    Then it prints "Linked other-db and shop: its variables set in preview."
    When I run `weft marketplace unlink shop-db shop`
    And I run `weft marketplace link other-db shop`
    Then it prints "Linked other-db and shop: its variables set in production."

  Scenario: A service is backed up to the bucket the team has connected, with no key given again
    Given the service "shop-db" runs on "srv_db", whose agent last called at "1970-01-01 00:01 UTC"
    When I run `weft marketplace backup-config shop-db --own-bucket`
    Then it fails with "the team has connected no bucket: connect one with `weft storage connect`"
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    When I run `weft marketplace backup-config shop-db --own-bucket --schedule "0 4 * * *"`
    Then it prints "Configured BYO-S3 backup for shop-db, to the team's own bucket, acme-weft, on the schedule 0 4 * * *."
    And it does not print "AKIAACME"
    When I run `weft marketplace backup shop-db`
    Then it prints "Started backup"
    Given the service "shop-db" is done with its backup
    When I run `weft storage disconnect`
    And I run `weft marketplace show shop-db`
    Then it prints "The team's bucket changed, so nothing is backed up"
    When I run `weft marketplace backup shop-db`
    Then it fails with "the team's bucket changed: the service's backups go to acme-weft/weft at https://s3.eu-central-1.amazonaws.com"

  Scenario: A service is backed up one last time before it is deleted, and stays if that fails
    Given the service "shop-db" runs on "srv_db", whose agent last called at "1970-01-01 00:01 UTC"
    And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft marketplace backup-config shop-db --own-bucket`
    When I run `weft marketplace delete shop-db --dry-run`
    Then it prints "Would back up shop-db to acme-weft first."
    And it prints "Nothing was changed."
    When I run `weft marketplace delete shop-db`
    Then it prints "Backing up shop-db to acme-weft first (bak_"
    And it prints "It is deleted once that is complete, and stays if it fails."
    When I run `weft marketplace show shop-db`
    Then it prints "deleted once this last backup is complete"
    Given the backup of the service "shop-db" failed, as "the bucket is full"
    When I run `weft marketplace show shop-db`
    Then it prints "not deleted, as its last backup failed: the bucket is full"
    When I run `weft marketplace delete shop-db`
    Then it prints "Backing up shop-db to acme-weft first (bak_"
    Given the service "shop-db" is done with its backup
    When I run `weft marketplace show shop-db`
    Then it fails with "the team has no marketplace service named shop-db"
    When I run `weft activity`
    Then it prints "deleted the marketplace service shop-db"

  Scenario: A service whose server is offline is deleted only without a last backup
    Given the service "shop-db" runs on "srv_db", whose agent last called at "1970-01-01 00:01 UTC"
    And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft marketplace backup-config shop-db --own-bucket`
    When 5 minutes pass
    And I run `weft marketplace delete shop-db`
    Then it fails with "its server srv_db is offline, and nothing was heard of it since 1970-01-01 00:01 UTC"
    When I run `weft marketplace delete shop-db --without-backup`
    Then it prints "Deleted marketplace service shop-db."
