Feature: Apps are placed on servers
  One app runs on one server: a project's production is one app, its previews another. Weft places each app
  when it is first built, on a server with nothing to do before one that is building, and of those on the one
  with the most free memory. It builds and serves it only there from then on, and shows which server holds what.
  A team adds servers, and may say what each takes (prod, preview, build); it never says where an app goes.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"

  Scenario: An app goes to the server with the most free memory
    Given a server with 2048 MB is connected
    And another server, srv_big, with 8192 MB calls in
    When I run `weft deploy shop`
    And srv_big asks for work
    And the server takes its next job
    Then srv_big is given the build of shop
    And the server had nothing to do
    And `weft servers list` shows "shop" on srv_big

  Scenario: A new app goes to a server with nothing to do before a bigger one that is building
    Given another server, srv_big, with 8192 MB calls in
    And another server, srv_2, with 2048 MB calls in
    And I ran `weft projects create blog --repo acme/blog`
    And I ran `weft deploy blog`
    When srv_big asks for work
    Then srv_big is given the build of blog
    When I run `weft deploy shop --dry-run`
    Then it prints "srv_2"
    When I run `weft deploy shop`
    And srv_2 asks for work
    Then srv_2 is given the build of shop
    And `weft servers list` shows "shop" on srv_2

  Scenario: Two new apps go to two servers with nothing to do
    Given another server, srv_big, with 8192 MB calls in
    And another server, srv_2, with 2048 MB calls in
    And I ran `weft projects create blog --repo acme/blog`
    And I ran `weft deploy blog`
    And I ran `weft deploy shop`
    When srv_big asks for work
    Then srv_big is given the build of blog
    When srv_2 asks for work
    Then srv_2 is given the build of shop

  Scenario: A dry run names the server that an app nothing runs yet is moving to
    Given another server, srv_1, with 2048 MB calls in
    And I ran `weft deploy shop`
    When srv_1 asks for work
    Then srv_1 is given the build of shop
    Given another server, srv_2, with 2048 MB calls in
    When I run `weft servers drain srv_1`
    Then it prints "Moving shop from srv_1 to srv_2"
    When I run `weft deploy shop --dry-run`
    Then it prints "srv_2"

  Scenario: A new app waits for a server that is building when no other takes it
    Given another server, srv_big, with 8192 MB calls in
    And another server, srv_2, with 2048 MB calls in
    And I ran `weft servers label srv_2 preview`
    And I ran `weft projects create blog --repo acme/blog`
    And I ran `weft deploy blog`
    When srv_big asks for work
    Then srv_big is given the build of blog
    When I run `weft deploy shop`
    And srv_2 asks for work
    Then srv_2 is given nothing
    And `weft servers list` shows "shop" on no server
    When srv_big asks for work
    Then srv_big is given the build of shop

  Scenario: A deploy that waits behind another build says so, and what would help, until its own begins
    Given srv_1, with 4096 MB and nothing labelled by hand, calls in
    And srv_1 says its processor is x86_64
    And I ran `weft projects create blog --repo acme/blog`
    And srv_1 runs shop
    And srv_1 is building blog
    When I run `weft deploy shop`
    Then `weft deployments list shop` says "waiting for a server: srv_1 is building blog, and this build is next in line"
    And `weft deployments list shop` does not say "bucket"
    Given srv_2, with 4096 MB and nothing labelled by hand, calls in
    And srv_2 says its processor is x86_64
    Then `weft deployments list shop` says "this build is next in line. With a bucket connected (`weft storage connect`), srv_2 could build it now"
    When srv_1 reports the build done
    And srv_1 asks for work
    Then srv_1 is given the build of shop
    And `weft deployments list shop` does not say "waiting for a server"

  Scenario: A deploy that waits behind a one-off command says so
    Given srv_1, with 4096 MB and nothing labelled by hand, calls in
    And I ran `weft projects create blog --repo acme/blog`
    And srv_1 runs blog
    And srv_1 runs shop
    And srv_1 is running a one-off command of blog
    When I run `weft deploy shop`
    Then `weft deployments list shop` says "waiting for a server: srv_1 is running a command for blog, and this build is next in line"

  Scenario: A server takes its own older deploy before a new app
    Given another server, srv_1, with 8192 MB calls in
    And I ran `weft deploy shop`
    And I ran `weft projects create blog --repo acme/blog`
    When srv_1 asks for work
    And srv_1 reports the build done
    And I run `weft deploy shop`
    And I run `weft deploy blog`
    And srv_1 asks for work
    Then srv_1 is given the build of shop
    And `weft servers list` shows "blog" on no server

  Scenario: An app stays on its server, and only that server routes to it
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And another server, srv_big, with 65536 MB calls in
    When I run `weft deploy shop`
    And srv_big asks for work
    And the server takes its next job
    Then srv_big is given nothing
    And the server built it and reported back
    And `weft servers list` shows "shop" on srv_1
    And the routes for srv_big send nothing to shop.weft.test
    And the router on that server answers "shop.weft.test/" with "built"

  Scenario: A deploy sets aside the memory its project says by the time a server takes it
    Given a server with 4096 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    When I run `weft servers list`
    Then it prints "512/4096 MB"
    Given shop's production is set to 2048 MB
    When I run `weft deploy shop`
    And the server takes its next job
    Then the server built it and reported back
    When I run `weft servers list`
    Then it prints "2048/4096 MB"

  Scenario: A deploy that needs more memory than its server has waits, and holds up no other app
    Given a server with 2048 MB is connected
    And I ran `weft projects create blog --repo acme/shop`
    And I ran `weft deploy shop`
    And the server took its next job
    And shop's production is set to 4096 MB
    When I run `weft deploy shop`
    And I run `weft deploy blog`
    And the server takes its next job
    Then the server built it and reported back
    And the router on that server answers "blog.weft.test/" with "built"
    When the server takes its next job
    Then the server had nothing to do
    And `weft deployments list shop` says "shop needs 4096 MB, and srv_1, where it runs, has room for 1536 MB"
    And the router on that server answers "shop.weft.test/" with "built"
    When I run `weft servers list`
    Then it prints "1024/2048 MB"

  Scenario: An app set to less memory frees the difference once its deploy is live, and answers all along
    Given the repository acme/shop is an app that answers "v1"
    And a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And requests to shop.weft.test keep arriving
    And shop's production is set to 128 MB
    And the repository acme/shop changes to answer "v2", in a build that waits
    When I run `weft deploy shop`
    Then the router on that server answers "shop.weft.test/" with "v1 at /"
    When the server begins to build
    And I run `weft servers list`
    Then it prints "512/2048 MB"
    And the router on that server answers "shop.weft.test/" with "v1 at /"
    When that build ends
    Then the server built it and reported back
    When I run `weft servers list`
    Then it prints "128/2048 MB"
    And the router on that server answers "shop.weft.test/" with "v2 at /"
    And every request was answered

  Scenario: A deploy with less memory that fails takes none from the version that runs
    Given the repository acme/shop is an app that answers "v1"
    And a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And requests to shop.weft.test keep arriving
    And shop's production is set to 128 MB
    And the repository acme/shop changes to a build that waits, says "no such module" and fails
    When I run `weft deploy shop`
    Then the router on that server answers "shop.weft.test/" with "v1 at /"
    When the server begins to build
    Then the router on that server answers "shop.weft.test/" with "v1 at /"
    When that build ends
    Then the server reported "no such module"
    When I run `weft servers list`
    Then it prints "512/2048 MB"
    And the router on that server answers "shop.weft.test/" with "v1 at /"
    And every request was answered

  Scenario: The memory an app no longer needs goes to an app that waited for it
    Given the repository acme/shop is an app that answers "v1"
    And a server with 768 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And requests to shop.weft.test keep arriving
    And I ran `weft projects create blog --repo acme/shop`
    When I run `weft deploy blog`
    And the server takes its next job
    Then the server had nothing to do
    And `weft servers list` shows "blog" on no server
    Given shop's production is set to 128 MB
    And the repository acme/shop changes to answer "v2", in a build that waits
    When I run `weft deploy shop`
    And the server begins to build
    And I run `weft servers list`
    Then it prints "512/768 MB"
    And the router on that server answers "shop.weft.test/" with "v1 at /"
    When that build ends
    Then the server built it and reported back
    And the router on that server answers "shop.weft.test/" with "v2 at /"
    When the server takes its next job
    Then the server built it and reported back
    When I run `weft servers list`
    Then it prints "640/768 MB"
    And the router on that server answers "blog.weft.test/" with "v2 at /"
    And the router on that server answers "shop.weft.test/" with "v2 at /"
    And every request was answered

  Scenario: A server with 200 MB free says so, and still takes an app set to less memory
    Given a server with 2376 MB is connected
    And I ran `weft projects create blog --repo acme/shop`
    And I ran `weft projects create news --repo acme/shop`
    And I ran `weft projects update shop --memory-production 2048`
    And I ran `weft projects update blog --memory-production 128`
    And I ran `weft deploy shop`
    And the server took its next job
    And I ran `weft deploy blog`
    And the server took its next job
    When I run `weft servers list`
    Then it prints "2176/2376 MB"
    And it prints "200 MB free: room only for an app set to less memory"
    When I run `weft projects update news --memory-production 128`
    And I run `weft deploy news`
    And the server takes its next job
    Then the server built it and reported back
    When I run `weft servers list`
    Then it prints "full: new apps wait for another server"

  Scenario: Previews are an app of their own, placed apart from production
    Given a server with 2048 MB is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And another server, srv_big, with 8192 MB calls in
    When I run `weft deploy shop --branch feature/login`
    And srv_big asks for work
    Then srv_big is given the build of shop
    And `weft servers list` shows "shop previews" on srv_big

  Scenario: A server labelled for previews takes no production app
    Given a server with 2048 MB is connected
    And the server took its next job
    And another server, srv_big, with 65536 MB calls in
    And I ran `weft servers label srv_big preview`
    When I run `weft deploy shop`
    And srv_big asks for work
    And the server takes its next job
    Then srv_big is given nothing
    And the server built it and reported back
    And `weft servers list` shows "shop" on srv_1

  Scenario: A label placement does not read is refused
    Given a server with 2048 MB is connected
    And the server took its next job
    When I run `weft servers label srv_1 gpu`
    Then the command fails with exit code 3
    And it says "`gpu` is not a server label"
