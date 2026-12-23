Feature: Builds on build servers
  A team may keep its builds off the servers that run its apps: it labels one or more servers `build`, the others
  `prod` or `preview`, and connects its own bucket. Each deploy is then built on a build server and kept in the
  bucket, and the server its app runs on takes it from there; the deploy is ready once that server has it. A build
  that fails on a build server fails the deploy, and the app's server builds nothing. With no bucket, or no build
  server online, a deploy is built where its app runs, as before.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`

  Rule: The control plane hands a deploy's build to a build server, and its job to the app's server

    Background:
      Given another server, srv_app, with 4096 MB calls in
      And I ran `weft servers label srv_app prod,preview`
      And a build server, srv_build, with 4096 MB calls in
      And I ran `weft servers label srv_build build`

    Scenario: A deploy is built on the build server and served by the app's server
      Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      When I run `weft deploy shop`
      And srv_app asks for work
      Then srv_app is given nothing
      When srv_build asks for work
      Then srv_build is given the build of shop to build ahead
      When srv_build reports the build done
      Then `weft deployments list shop` shows the latest deployment as "building"
      When srv_app asks for work
      Then srv_app is given the build of shop to run
      When srv_app reports the build done
      Then `weft deployments list shop` shows the latest deployment as "ready"
      And `weft servers list` shows "shop" on srv_app

    Scenario: A build that fails on the build server fails the deploy, and the app's server builds nothing
      Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      When I run `weft deploy shop`
      And srv_app asks for work
      And srv_build asks for work
      And srv_build reports the build failed with "npm run build exited with 1"
      Then `weft deployments list shop` shows the latest deployment as "failed"
      And `weft deployments list shop` says "built on srv_build: npm run build exited with 1"
      When srv_app asks for work
      Then srv_app is given nothing

    Scenario: With no build server online, the app's server builds the deploy itself
      Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      When I run `weft deploy shop`
      And two minutes pass
      And srv_app asks for work
      Then srv_app is given the build of shop to run

    Scenario: A build server with another kind of processor does not count, and the app's server builds the deploy itself
      Given srv_app says its processor is x86_64
      And srv_build says its processor is aarch64
      And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      When I run `weft deploy shop`
      And srv_app asks for work
      Then srv_app is given the build of shop to run
      When srv_build asks for work
      Then srv_build is given nothing

    Scenario: Of two build servers, the one with the app's server's kind of processor builds, whichever asks first
      Given a build server, srv_same, with 4096 MB calls in
      And I ran `weft servers label srv_same build`
      And srv_app says its processor is aarch64
      And srv_build says its processor is x86_64
      And srv_same says its processor is aarch64
      And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      When I run `weft deploy shop`
      And srv_app asks for work
      Then srv_app is given nothing
      When srv_build asks for work
      Then srv_build is given nothing
      When srv_same asks for work
      Then srv_same is given the build of shop to build ahead

    Scenario: Without the team's bucket, a deploy is built where its app runs
      When I run `weft deploy shop`
      And srv_app asks for work
      Then srv_app is given the build of shop to run
      When srv_build asks for work
      Then srv_build is given nothing

    Scenario: A new app goes to a server with nothing to do before one that waits for a build server
      Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      And another server, srv_2, with 2048 MB calls in
      And I ran `weft servers label srv_2 prod`
      And I ran `weft projects create blog --repo acme/blog`
      When I run `weft deploy shop`
      And I run `weft deploy blog`
      And srv_app asks for work
      And srv_app asks for work
      And srv_2 asks for work
      Then `weft servers list` shows "shop" on srv_app
      And `weft servers list` shows "blog" on srv_2

    Scenario: Two build servers build two new apps for the one server that takes them
      Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      And a build server, srv_build2, with 4096 MB calls in
      And I ran `weft servers label srv_build2 build`
      And I ran `weft projects create blog --repo acme/blog`
      When I run `weft deploy shop`
      And I run `weft deploy blog`
      And srv_app asks for work
      And srv_app asks for work
      Then `weft servers list` shows "shop" on srv_app
      And `weft servers list` shows "blog" on srv_app
      When srv_build asks for work
      Then srv_build is given the build of shop to build ahead
      When srv_build2 asks for work
      Then srv_build2 is given the build of blog to build ahead

  Rule: Real servers hand the build over in the team's bucket

    Background:
      Given the repository acme/shop is an app that answers "hello"
      And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
      And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
      And srv_1 with 1024 MB is connected
      And srv_2 with 1024 MB is connected
      And I ran `weft servers label srv_1 prod,preview`
      And I ran `weft servers label srv_2 build`

    Scenario: The build server builds, and the app's server takes the build from the bucket and builds nothing
      When I run `weft deploy shop`
      Then shop's production is served by srv_1
      And srv_1 ran no build for shop
      When I run `weft logs shop`
      Then it prints "built ahead on srv_2 and kept in the team's bucket, for the server that runs it"
      And it prints "took the build from the team's bucket: nothing was cloned or built"

    Scenario: What the build server's build found is listed on the deployment
      Given the repository acme/shop also has a Dockerfile
      When I run `weft deploy shop`
      Then shop's production is served by srv_1
      And `weft deployments list shop` says "Dockerfile: (whole file): present, but Procfile takes precedence, so it is not used"
