Feature: A build starts from what the project's last build kept
  Each project's builds keep what they download and what their framework caches, for the next one (decision 0079).
  Every command of a build is given the same home, which the next build is given again, where npm, pnpm, Yarn and
  Bun keep what they fetched; and the folders a framework caches its work in are put back before it builds, as
  Vercel keeps them (Next.js's .next/cache, Gatsby's .cache and public, Eleventy's .cache, Nuxt's .nuxt; decision
  0155), unless the commit holds one of them. Production's builds and previews' keep theirs apart, so no branch
  changes what production builds from; a preview with nothing of its own starts from what production's builds kept.
  With the team's bucket connected, what a build kept goes there too, for a server that has not built the project
  before. A project with VERCEL_FORCE_NO_BUILD_CACHE set to 1 builds from nothing.

  Background:
    Given the control plane is running

  Scenario: A project's next build starts from what its last one kept
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop counts its builds in its build's home
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "build 2"
    When I run `weft logs shop`
    Then it prints "started from what production's last build kept on this server"

  Scenario: A Gatsby build starts from the .cache and public folder its last build left, as on Vercel
    Given I ran `weft projects create blog --repo acme/blog`
    And the repository acme/blog is a Gatsby site that counts its builds in .cache
    And a server is connected
    And I ran `weft deploy blog`
    And the server took its next job
    When I run `weft deploy blog`
    And the server takes its next job
    Then the router on that server answers "blog.weft.test/" with "build 2, its public folder kept from build 1"
    When I run `weft logs blog`
    Then it prints "put public back as the last build kept it"

  Scenario: A cache folder the commit holds is built as the commit has it
    Given I ran `weft projects create blog --repo acme/blog`
    And the repository acme/blog is a Gatsby site that counts its builds in .cache and commits its public folder
    And a server is connected
    And I ran `weft deploy blog`
    And the server took its next job
    When I run `weft deploy blog`
    And the server takes its next job
    Then the router on that server answers "blog.weft.test/" with "build 1, its public folder kept from the commit"
    When I run `weft logs blog`
    Then it prints "the commit holds public, so its framework's caches are neither put back nor kept"

  Scenario: A preview starts from what production's builds kept, and never changes it
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop counts its builds in its build's home
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft deploy shop --branch feature/login`
    And the server takes its next job
    And I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "build 2"
    When I run `weft logs shop`
    Then it prints "started from what production's last build kept on this server, as previews have kept nothing yet"

  Scenario: A server new to the project starts from what the team's bucket kept
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop counts its builds in its build's home
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the bucket "acme-weft" comes to hold shop's build
    And the bucket "acme-weft" comes to hold what shop's production builds kept
    When the server starts again with a new data folder
    And the server takes its next job
    And I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "build 2"
    When I run `weft logs shop`
    Then it prints "started from what production's last build kept in the team's bucket"

  Scenario: A project told to build without the cache builds from nothing
    Given I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop counts its builds in its build's home
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft env set shop VERCEL_FORCE_NO_BUILD_CACHE 1`
    And I run `weft deploy shop`
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "build 1"
    When I run `weft logs shop`
    Then it prints "started from nothing, as VERCEL_FORCE_NO_BUILD_CACHE says"
