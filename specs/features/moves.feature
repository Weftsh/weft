Feature: Moving apps between servers
  An app moves whole to another of its team's servers that takes its kind and has room (decision 0071): when a
  person drains a server (until they stop the drain), and when the autoscaler drains one it made as load drops. The server it leaves holds the
  app's requests while it stops it, so the app never runs on two servers, then forwards them to the new one until
  every resolver has forgotten the old address: no request fails. With the team's bucket connected the new server
  takes the app's build from it; without one it builds the same commit again. Over HTTPS its visitors are led to the
  new server only once that has the app's certificates (`specs/tla/MovedCertificates.tla`). Where Weft makes a server
  here, that is srv_2.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop is an app that answers "hello"

  Scenario: Draining a server moves its app to another, and no request fails
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And requests for shop keep arriving at srv_1
    When I run `weft servers drain srv_1`
    Then it prints "Moving shop from srv_1 to srv_2"
    And shop's production is served by srv_2
    And srv_1 stopped shop before srv_2 started it
    And no request for shop failed
    And `weft servers list` shows srv_1 as "draining", running nothing

  Scenario: A drain leaves the marketplace services where they are, and says what to do to have one elsewhere
    Given srv_1 with 1024 MB runs shop's production
    And the marketplace service shop-db is on srv_1
    And srv_2 with 1024 MB is connected
    When I run `weft servers drain srv_1`
    Then it prints "Moving shop from srv_1 to srv_2"
    And it prints "shop-db stays on srv_1 and goes on running: a service does not move. To have it on another server, back it up, delete it once the backup is complete, then provision it there, restore the backup and link it to its apps again."
    And shop's production is served by srv_2
    And the marketplace service shop-db is still on srv_1

  Scenario: Stopping a drain lets the server take apps again, and the move under way goes on to its end
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When I run `weft servers drain srv_1`
    And I run `weft servers undrain srv_1`
    Then it prints "srv_1 takes apps again"
    And shop's production is served by srv_2
    And `weft servers list` shows srv_1 as "online", running nothing

  Scenario: While an app moves, the servers list says so on both servers, and then what the one it left forwards
    Given srv_1 with 1024 MB runs shop's production
    And srv_2's agent has called in with 1024 MB
    And I ran `weft domains add shop example.com`
    When I run `weft servers drain srv_1`
    Then `weft servers list` says "moving shop from srv_1 to srv_2: srv_2 is getting its build" under srv_1 and srv_2
    When shop's move to srv_2 is over
    Then `weft servers list` says under srv_1 that it forwards example.com until its A record points at srv_2's address

  Scenario: With the team's bucket connected, the app moves without a rebuild
    Given a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    When I run `weft servers drain srv_1`
    Then shop's production is served by srv_2
    And srv_2 ran no build for shop

  Scenario: Without a bucket, the new server builds the same commit again
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And the repository acme/shop changes to answer "something newer"
    When I run `weft servers drain srv_1`
    Then shop's production is served by srv_2
    And srv_2 built the commit srv_1 had built

  Scenario: A move whose build cannot be staged leaves the app where it was
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And the repository acme/shop can no longer be read
    When I run `weft servers drain srv_1`
    Then `weft activity` says the move of shop to srv_2 stopped, and why
    And shop's production is still served by srv_1

  Scenario: A deploy that waits for memory says that its app moves first, and to which server
    Given srv_1 with 1200 MB runs shop's production
    And srv_2's agent, which takes memory figures, has called in with 4096 MB
    And shop's production is set to 2048 MB
    When I run `weft deploy shop --dry-run`
    Then it prints "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB: it moves to srv_2 first"
    When I run `weft deploy shop`
    And Weft takes its moves a step
    Then `weft deployments list shop` says "shop is moving to srv_2, which has room for its 2048 MB: the deploy starts once it is there"
    And shop's production is still served by srv_1

  Scenario: A deploy that waits for memory no server has says what helps
    Given srv_1 with 1200 MB runs shop's production
    And srv_2's agent, which takes memory figures, has called in with 700 MB
    And shop's production is set to 2048 MB
    When I run `weft deploy shop`
    Then `weft deployments list shop` says "shop needs 2048 MB, and no server has that much free (the most is 700 MB on srv_2): lower its memory, or connect a server"
    And shop's production is still served by srv_1

  Scenario: Production that runs a promoted preview is drained after the previews, and no request fails
    Given srv_1 with 1024 MB runs shop's production
    And shop's production on srv_1 runs the preview of branch idea, promoted
    And srv_2 with 1024 MB is connected
    And requests for shop keep arriving at srv_1
    When I run `weft servers drain srv_1`
    Then shop's previews run on srv_2
    And shop's production is still served by srv_1
    When Weft takes its moves a step
    Then shop's production is served by srv_2
    And no request for shop failed

  Scenario: Production that runs a promoted preview moves by itself, its preview runs on where it was, and no request fails
    Given srv_1 with 1024 MB runs shop's production
    And shop's production on srv_1 runs the preview of branch idea, promoted
    And srv_2 with 1024 MB is connected
    And requests for shop keep arriving at srv_1
    When the autoscaler moves shop's production from srv_1 to srv_2
    Then shop's production is served by srv_2
    And srv_1 still runs shop's previews
    And no request for shop failed

  Scenario: Production that runs a promoted preview stays up as the previews leave its server, and starts again after a crash
    Given srv_1 with 1024 MB runs shop's production
    And shop's production on srv_1 runs the preview of branch idea, promoted
    And srv_2 with 1024 MB is connected
    And requests for shop keep arriving at srv_1
    When the autoscaler moves shop's previews from srv_1 to srv_2
    Then shop's previews run on srv_2
    And shop's production is still served by srv_1
    And no request for shop failed
    When shop's processes on srv_1 die
    Then shop's production is still served by srv_1

  Scenario: A drain stops where an app fits nowhere, and says so
    Given srv_1 with 1024 MB runs shop's production
    When I run `weft servers drain srv_1`
    Then the command fails with exit code 6
    And it says "shop's production fits on no other server"
    And shop's production is still served by srv_1

  Scenario: Without a bucket, a server that runs an app deployed from a folder is not drained, and says what to do
    Given a folder holding an app whose message.txt says "hello at /"
    And srv_1 with 1024 MB runs shop's production, deployed from the folder
    And srv_2 with 1024 MB is connected
    When I run `weft servers drain srv_1`
    Then the command fails with exit code 6
    And it says "no other server can get the build of shop's production, which was deployed from a folder (connect a bucket with `weft storage connect` and deploy it again, or deploy it from its repository): srv_1 keeps its apps"
    And srv_1 is "online", and no app moves
    And shop's production is still served by srv_1

  Scenario: A bucket connected after an app was deployed from a folder does not hold its build yet, and a drain says so
    Given a folder holding an app whose message.txt says "hello at /"
    And srv_1 with 1024 MB runs shop's production, deployed from the folder
    And srv_2 with 1024 MB is connected
    And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    When I run `weft servers drain srv_1`
    Then the command fails with exit code 6
    And it says "the build of shop's production, which was deployed from a folder, is not in the team's bucket yet, so no other server can get it: srv_1 keeps its apps (try again in a few minutes, or deploy it again)"
    And srv_1 is "online", and no app moves
    When 2 minutes pass for Weft and its servers
    Then the bucket "acme-weft" comes to hold shop's build
    When I run `weft servers drain srv_1`
    Then shop's production is served by srv_2

  Scenario: The app from a folder is not the first to move, and still nothing moves
    Given srv_1 with 2048 MB runs shop's production
    And a folder holding an app whose message.txt says "hello from docs"
    And docs, deployed from the folder, is live on srv_1 too
    And srv_2 with 2048 MB is connected
    When I run `weft servers drain srv_1`
    Then the command fails with exit code 6
    And it says "no other server can get the build of docs's production, which was deployed from a folder"
    And srv_1 is "online", and no app moves
    And shop's production is still served by srv_1

  Scenario: When load drops, apps move off the extra server and it is destroyed with no failed requests
    Given srv_1 with 4096 MB is connected
    And I ran `weft clouds connect hetzner --region fsn1 --max-servers 2` with the hetzner token "provider-token"
    And a server Weft made runs shop's production
    And requests for shop keep arriving at the server Weft made
    When 6 minutes pass
    And the autoscaler looks at the pool
    And shop's move to srv_1 is over
    And the autoscaler looks at the pool
    Then shop's production is served by srv_1
    And no request for shop failed
    And the cloud holds no servers of Weft's

  Scenario: A production whose custom domain is an A record moves only by hand, which says which record to change
    Given srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And I ran `weft domains add shop example.com`
    When I run `weft servers drain srv_1`
    Then it prints "point example.com's A record at srv_2's address, 127.0.0.2"
    And shop's production is served by srv_2

  Scenario: An app that moves to the server at the edge address answers over HTTPS the whole time
    Given servers serve HTTPS, with certificates from an authority that takes 3 seconds over each
    And a server Weft made holds the edge address
    And srv_1 with 1024 MB runs shop's production
    And I ran `weft domains add shop shop.example.com`
    And requests for shop and shop.example.com keep arriving over HTTPS at the edge address
    When shop's production moves from srv_1 to the server that holds the edge address
    Then no connection was refused, and no request failed
    And shop's production is served by the server that holds the edge address

  Scenario: An app that moves away from the server at the edge address answers over HTTPS the whole time
    Given servers serve HTTPS, with certificates from an authority that takes 3 seconds over each
    And a server Weft made holds the edge address
    And the server that holds the edge address runs shop's production
    And srv_1 with 1024 MB is connected
    And requests for shop keep arriving over HTTPS at the edge address
    When shop's production moves from the server that holds the edge address to srv_1
    Then no connection was refused, and no request failed
    And shop's production is served by srv_1

  Scenario: An app that moves between two servers, the edge address at a third, answers over HTTPS the whole time
    Given servers serve HTTPS, with certificates from an authority that takes 3 seconds over each
    And a server Weft made holds the edge address
    And srv_1 with 1024 MB runs shop's production
    And srv_3 with 1024 MB is connected
    And requests for shop keep arriving over HTTPS at the edge address
    When shop's production moves from srv_1 to srv_3
    Then no connection was refused, and no request failed
    And shop's production is served by srv_3

  Scenario: Without an edge address, an app that moves answers over HTTPS wherever Weft's DNS leads its visitors
    Given the control plane answers DNS for its domains inside one network
    And servers serve HTTPS, with certificates from an authority that takes 3 seconds over each
    And srv_1 with 1024 MB runs shop's production
    And srv_2 with 1024 MB is connected
    And requests for shop keep arriving over HTTPS at the address Weft's DNS gives
    When shop's production moves from srv_1 to srv_2
    Then no connection was refused, and no request failed
    And shop's production is served by srv_2

  Scenario: A preview under the wildcard certificate answers over HTTPS the whole time it moves
    Given the control plane answers DNS for its domains inside one network
    And servers serve HTTPS, with certificates from an authority that takes 3 seconds over each
    And a server Weft made holds the edge address
    And srv_1 with 1024 MB runs shop's production
    And shop's preview of idea runs on srv_1
    And I ran `weft bypass create shop`
    And srv_3 with 1024 MB is connected
    And requests for idea--shop.preview.test keep arriving over HTTPS at the edge address
    When shop's previews move from srv_1 to srv_3
    Then no connection was refused, and no request failed
    And the authority was asked for no certificate of idea--shop.preview.test's own

  Scenario: While the authority refuses its new server, an app answers over HTTPS from the old one, for a day
    Given servers serve HTTPS, with certificates from an authority that takes 3 seconds over each
    And a server Weft made holds the edge address
    And srv_1 with 1024 MB runs shop's production
    And requests for shop keep arriving over HTTPS at the edge address
    And the authority gives no more certificates
    When shop's production moves from srv_1 to the server that holds the edge address, and 23 hours pass
    Then no connection was refused, and no request failed
    When the day since the move began is over
    Then shop's move is over
    And `weft activity` says the server that holds the edge address has no certificate for shop.weft.test, and why
