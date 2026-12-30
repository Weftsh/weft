Feature: Servers scale with load
  Connect a cloud account once, with the most servers Weft may run there, and Weft adds a server when apps
  fill the ones there are, and says what it did and why in the activity log. A dry run only says what it
  would do. A server Weft made is drained and destroyed once the load is low: its apps move to the team's
  other servers first, one at a time, unless one fits nowhere or is a production that a custom domain reaches
  by that server's address, which only its owner can point elsewhere (decision 0071). One that a marketplace service is
  on stays, since a service does not move. Servers the team
  connected itself are never removed (decision 0025). A server whose agent never calls in is given up on and destroyed, and a server
  whose creation went unanswered is found by asking the cloud, so none is billed unseen or made twice
  (decision 0038). It reads load as well as memory (decision 0093): a server whose apps keep its processors busy for
  three minutes, whose app answers slower as it is asked more, or whose apps' rising requests would fill it within ten
  minutes, has its busiest app moved to a quiet server labelled for it with room, or a server added for it; a short spike is not
  pressure; and some server always keeps room for one more production app, so a deploy lands on headroom.
  Where nothing else is to be done, and before it says that it holds at the limit, apps move off a full server onto an
  almost empty one, one at a time, until no two are 30 points of their memory apart (decision 0246).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop builds with "mkdir -p out && echo built > out/index.html" into "out"

  Scenario: A server is added when apps fill the ones there are, and the activity log says why
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "512 of 600 MB is set aside on active servers (85%), above 80%"
    And `weft servers list` shows the new server as "provisioning"

  Scenario: A server added near the account's limit says so once, with the command that raises it
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "in hetzner, near its limit: 1 of 2 servers, so one more and Weft adds no more; raise it with `weft clouds limit hetzner 4`"

  Scenario: A dry run says what it would do, and does nothing
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft clouds scaling hetzner dry-run`
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "would add a server in hetzner"
    And the cloud holds no servers of Weft's

  Scenario: With room to spare, nothing is added
    Given a server with 4096 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it does not print "autoscaler:"
    And the cloud holds no servers of Weft's

  Scenario: A server Weft made that runs no apps is drained, then destroyed
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 4096 MB
    When the autoscaler looks at the pool
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "draining srv_"
    And it prints "destroyed srv_"
    And the cloud holds no servers of Weft's
    And `weft servers list` shows the new server as "removed"

  Scenario: A server Weft made that runs no apps stays while a marketplace service is on it
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 4096 MB
    And the marketplace service shop-db is on the server Weft made
    When the autoscaler looks at the pool
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it does not print "draining srv_"
    And the cloud holds 1 server of Weft's
    And `weft servers list` shows the new server as "online"

  Scenario: A server running an app is not destroyed, even by hand
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 8192 MB
    And I ran `weft deploy shop`
    And the server Weft made asks for work
    When I try to destroy the server Weft made
    Then the command fails with exit code 6
    And it says "still runs 1 app(s): drain it first"

  Scenario: A server a marketplace service is on is not destroyed, even by hand
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 8192 MB
    And the marketplace service shop-db is on the server Weft made
    When I try to destroy the server Weft made
    Then the command fails with exit code 6
    And it says "runs shop-db, and a service does not move to another server: back it up"
    And the cloud holds 1 server of Weft's

  Scenario: A server whose agent never calls in is given up on and destroyed, and scaling carries on
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    When 16 minutes pass
    And the autoscaler looks at the pool
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "gave up on srv_"
    And it prints "never called in within 15 minutes"
    And it prints "destroyed srv_"
    And the cloud holds no servers of Weft's

  Scenario: A server Weft made that runs apps is drained by moving them to the team's other servers
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 8192 MB
    And I ran `weft deploy shop`
    And the server Weft made asks for work
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "its apps move to the team's other servers, one at a time"
    And it prints "moving shop's production from srv_"
    And `weft servers list` shows the new server as "draining"

  Scenario: A server made while the cloud's answer was lost is found, and never made twice
    Given a server with 4096 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 1` with the hetzner token "provider-token"
    And the cloud will make the next server but lose its answer
    When I run `weft servers create hetzner`
    Then the command fails with exit code 7 saying "may have been made: it keeps its place under the limit"
    When I run `weft servers create hetzner`
    Then it says "at its limit of 1"
    And the cloud holds 1 server of Weft's
    When 11 minutes pass
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "found srv_"
    And the cloud holds 1 server of Weft's


  Scenario Outline: A server whose apps keep its processors busy adds a server in <provider>, and its busiest app moves there
    Given another server, srv_a, with 4096 MB and 2 processors calls in
    And I ran `weft clouds connect <provider> --region <region> --max-servers 3` with the <provider> token "provider-token"
    And shop and blog run on srv_a
    And shop used 60% of srv_a's processors in each of the last 15 minutes
    And blog used 30% of srv_a's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "in <provider>"
    And it prints "srv_a's apps used 90%, 90% and 90% of its 2 processors in the last 3 minutes, above 80%, and no quiet server that takes one of its apps has room for it"
    And the cloud holds 1 server of Weft's
    When 5 minutes pass
    And the server Weft made calls in with 4096 MB and 2 processors
    And shop used 60% of srv_a's processors in each of the last 15 minutes
    And blog used 30% of srv_a's processors in each of the last 15 minutes
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: moving shop's production from srv_a to srv_"
    And it prints "srv_a's apps used 90%, 90% and 90% of its 2 processors in the last 3 minutes, above 80%; srv_"
    And it prints "is quiet and has room for it"

    Examples:
      | provider     | region |
      | digitalocean | fra1   |
      | hetzner      | fsn1   |
      | vultr        | ewr    |

  Scenario: A spike shorter than three minutes adds no server
    Given another server, srv_a, with 4096 MB and 2 processors calls in
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And shop and blog run on srv_a
    And shop used 20% of srv_a's processors in each of the last 15 minutes
    And blog used 10% of srv_a's processors in each of the last 15 minutes
    And shop used 75% of srv_a's processors in each of the last 2 minutes
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it does not print "autoscaler:"
    And the cloud holds no servers of Weft's

  Scenario: Requests rising fast enough to fill a server within ten minutes add a server before it is full
    Given another server, srv_a, with 4096 MB and 2 processors calls in
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And shop and blog run on srv_a
    And shop's requests on srv_a rose from 100 to 800 a minute over the last 15 minutes, each taking 75 ms of CPU
    And blog used 5% of srv_a's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "srv_a's apps are asked more each minute: at the CPU each request takes now, they would use 86% of its 2 processors in 10 minutes, up from 51%, above 80%, and no quiet server that takes one of its apps has room for it"

  Scenario: An app answering slower as it is asked more moves to a quiet server
    Given another server, srv_a, with 4096 MB and 2 processors calls in
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And shop and blog run on srv_a
    And another server, srv_b, with 4096 MB and 2 processors calls in
    And blog used 20% of srv_a's processors in each of the last 15 minutes
    And shop on srv_a answered 95 in 100 requests within 40 ms, asked 300 times a minute, for the last 15 minutes
    And shop on srv_a answered 95 in 100 requests within 400 ms, asked 600 times a minute, for the last 3 minutes
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: moving shop's production from srv_a to srv_b"
    And it prints "shop's production on srv_a took up to 400 ms to answer 95 in 100 requests in each of the last 3 minutes, against 40 ms before, asked at least 600 times a minute against 300; srv_b is quiet and has room for it"

  Scenario Outline: No production moves to a quiet server labelled only <label>
    Given another server, srv_a, with 4096 MB and 2 processors calls in
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 1` with the hetzner token "provider-token"
    And shop and blog run on srv_a
    And another server, srv_b, with 4096 MB and 2 processors calls in
    And I ran `weft servers label srv_b <label>`
    And shop used 60% of srv_a's processors in each of the last 15 minutes
    And blog used 30% of srv_a's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "and no quiet server that takes one of its apps has room for it"
    And it does not print "to srv_b"
    When 5 minutes pass
    And srv_b asks for work
    And the server Weft made calls in with 256 MB and 2 processors
    And shop used 60% of srv_a's processors in each of the last 15 minutes
    And blog used 30% of srv_a's processors in each of the last 15 minutes
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: held at the limit of 1 server in hetzner"
    And it does not print "to srv_b"

    Examples:
      | label   |
      | preview |
      | build   |

  Scenario: A production moves to a quiet server labelled for productions, past one with more room labelled for previews
    Given another server, srv_a, with 4096 MB and 2 processors calls in
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And shop and blog run on srv_a
    And another server, srv_b, with 4096 MB and 2 processors calls in
    And another server, srv_c, with 2048 MB and 2 processors calls in
    And I ran `weft servers label srv_b preview`
    And I ran `weft servers label srv_c prod`
    And shop used 60% of srv_a's processors in each of the last 15 minutes
    And blog used 30% of srv_a's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: moving shop's production from srv_a to srv_c"
    And it does not print "to srv_b"

  Scenario: Three new apps that each fit alone, and not together, add a server
    Given a server with 1200 MB is connected
    And the server took its next job
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft projects create blog --repo acme/shop`
    And I ran `weft projects create docs --repo acme/shop`
    And I ran `weft deploy shop`
    And I ran `weft deploy blog`
    And I ran `weft deploy docs`
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "apps waiting for a server need 512 MB; 0 of 1200 MB is set aside on active servers (0%)"
    And the cloud holds 1 server of Weft's

  Scenario: A server is added so the next deploy lands on room kept spare, not on a booting server
    Given a server with 900 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: added srv_"
    And it prints "512 of 900 MB is set aside on active servers (56%); no active server has room for another production app (512 MB)"

  Scenario: At the limit, apps move off two full servers onto an empty one, one at a time, and then nothing moves
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 1` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made, with 1024 MB, runs shop and blog
    And srv_b, with 1200 MB, runs docs and wiki
    And another server, srv_c, with 4096 MB and 2 processors calls in
    When the autoscaler looks 6 times, 5 minutes apart, and each app it moves arrives
    Then `weft servers list` shows 1 app on the server Weft made
    And `weft servers list` shows 1 app on srv_b
    And `weft servers list` shows 2 apps on srv_c
    When I run `weft activity`
    Then it prints "autoscaler: moving" 2 times
    And it prints "has 100% of its memory set aside and srv_c 0%: moving an app evens them out"
    And it prints "srv_b has 85% of its memory set aside and srv_c 12%: moving an app evens them out"
    And it does not print "held at the limit"

  Scenario: A hold names the account's own limit, also for a team with a server it connected itself
    Given a server with 600 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 1` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made calls in with 256 MB
    And I ran `weft deploy shop`
    And the server took its next job
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: held at the limit of 1 server in hetzner: raise it with `weft clouds limit hetzner 3`"
    And it prints "; at the limit of 1 server"
    And it does not print "at the limit of 2 server"

  Scenario: At the limit, with a server nearly empty and nothing that can move there, Weft says why and what would help
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 1` with the hetzner token "provider-token"
    And I ran `weft servers create hetzner`
    And the server Weft made, with 1024 MB, runs shop and blog
    And I ran `weft domains add shop shop.example`
    And another server, srv_c, with 4096 MB and 2 processors calls in
    And I ran `weft servers label srv_c preview`
    When I run `weft clouds list`
    Then it prints "hetzner is at its limit of 1: Weft adds no servers"
    And under it, indented, it says why apps stay, where <made> is the server Weft made:
      """
      srv_c has 100% of its memory free, and nothing can move there.
      shop's production stays on <made>, because shop.example points at that server's address, and no other server takes productions.
      srv_c takes only previews. `weft servers label srv_c prod,preview` lets production go there too.
      """
    When I run `weft clouds list --json`
    Then its JSON has the same sentences
    When I run `weft projects create docs --repo acme/docs`
    And I run `weft deploy docs`
    And the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: held at the limit of 1 server in hetzner"
    And the reason has the same sentences
    When I run `weft servers label srv_c prod,preview`
    And I run `weft clouds list`
    Then it does not print "nothing can move there"
    When I run `weft domains add blog blog.example`
    And I run `weft clouds list`
    Then under it, indented, it says why apps stay, where <made> is the server Weft made:
      """
      srv_c has 100% of its memory free, and nothing can move there.
      shop's production stays on <made>, because shop.example points at that server's address. `weft servers drain <made>` moves it, and says which record to change.
      """
    And running that drain empties the server Weft made

  Scenario: Only previews move to an empty server labelled for previews
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And srv_a, with 1536 MB, runs shop and blog
    And srv_a runs the previews of shop and blog
    And another server, srv_c, with 1024 MB and 2 processors calls in
    And I ran `weft servers label srv_c preview`
    When the autoscaler looks 5 times, 5 minutes apart, and each app it moves arrives
    And I run `weft activity`
    Then it prints "autoscaler: moving shop's previews from srv_a to srv_c"
    And it prints "autoscaler: moving blog's previews from srv_a to srv_c"
    And it does not print "production from srv_a"

  Scenario: A production with a custom domain on its server's address stays, and another app moves
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And srv_a, with 1024 MB, runs shop and blog
    And I ran `weft domains add shop example.com`
    And another server, srv_c, with 2048 MB and 2 processors calls in
    When the autoscaler looks 3 times, 5 minutes apart, and each app it moves arrives
    Then `weft servers list` shows "shop" on srv_a
    And `weft servers list` shows "blog" on srv_c

  Scenario: An app deployed from a folder stays, and another app moves
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And a folder holding an app whose message.txt says "hello"
    And another server, srv_a, with 1024 MB and 2 processors calls in
    And srv_a runs shop, deployed from the folder
    And srv_a runs blog too
    And another server, srv_c, with 2048 MB and 2 processors calls in
    When the autoscaler looks 3 times, 5 minutes apart, and each app it moves arrives
    Then `weft servers list` shows "shop" on srv_a
    And `weft servers list` shows "blog" on srv_c

  Scenario: On a busy server, an app deployed from a folder stays, and another app moves
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 3` with the hetzner token "provider-token"
    And a folder holding an app whose message.txt says "hello"
    And another server, srv_a, with 4096 MB and 2 processors calls in
    And srv_a runs shop, deployed from the folder
    And srv_a runs blog too
    And another server, srv_b, with 4096 MB and 2 processors calls in
    And shop used 60% of srv_a's processors in each of the last 15 minutes
    And blog used 30% of srv_a's processors in each of the last 15 minutes
    When the autoscaler looks at the pool
    And I run `weft activity`
    Then it prints "autoscaler: moving blog's production from srv_a to srv_b"
    And it does not print "shop's production"

  Scenario: The app whose move is cancelled stays where it is, and the next look moves another
    Given I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And srv_a, with 1024 MB, runs shop and blog
    And another server, srv_c, with 2048 MB and 2 processors calls in
    When the autoscaler looks at the pool
    And srv_c cannot build the app that moves to it
    And the autoscaler looks 3 times, 5 minutes apart, and each app it moves arrives
    And I run `weft activity`
    Then it prints "to srv_c: it stays on srv_a"
    And it prints "srv_c could not stage its build: no space left"
    And it prints "autoscaler: moving shop's production from srv_a to srv_c"
    And it prints "autoscaler: moving blog's production from srv_a to srv_c"
    And `weft servers list` shows 1 app on srv_a
    And `weft servers list` shows 1 app on srv_c
