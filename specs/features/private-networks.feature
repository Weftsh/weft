Feature: Private networks between a team's apps
  A team puts projects in a network, and their apps reach each other at `http://<project>.internal`, through the
  router, with no secret in their code. Apps no network joins never reach each other but through their public
  addresses, and a private project has none. Production calls production; a preview calls the same branch's preview,
  as Vercel's Related Projects pairs them, and production only where its network says so. The router tells the app
  who called, in a header it signs (decision 0167).

  Background:
    Given the control plane is running
    And I ran `weft projects create web --repo acme/web`
    And I ran `weft projects create api --repo acme/api`
    And I ran `weft projects create admin --repo acme/admin`
    And the repositories acme/web, acme/api and acme/admin are apps that call other apps and say who called them
    And a server whose apps have networks of their own is connected
    And I ran `weft deploy web`, `weft deploy api` and `weft deploy admin`, and the server took each job

  Scenario: Apps in one network reach each other, and an app outside it does not
    When I run `weft networks create shop`
    Then it prints "Created the network shop. Add projects with `weft networks add shop <project>...`."
    When I run `weft networks add shop web api`
    Then it prints "shop holds api and web: each reaches the others at http://<project>.internal."
    When the server refreshes its routes
    Then web's production gets "api's production, called by web's production" from "http://api.internal/"
    And api's production gets "web's production, called by api's production" from "http://web.internal/"
    And admin's production gets status 403 from "http://api.internal/", told "admin shares no network with api."

  Scenario: A project in two networks reaches both, and they do not reach each other
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    And I ran `weft networks create back-office` and `weft networks add back-office admin api`
    When the server refreshes its routes
    Then admin's production gets "api's production, called by admin's production" from "http://api.internal/"
    And web's production gets status 403 from "http://admin.internal/", told "web shares no network with admin."
    And admin's access log says "refused a call from web's production (web shares no network with admin)"

  Scenario: A private project has no public address, and its network still reaches it
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    When I run `weft access private api on`
    Then it prints "api is private: visitors are answered 404, and only the projects in its networks reach it, at http://api.internal."
    When the server refreshes its routes
    Then a visitor gets status 404 from "api.weft.test/"
    And web's production gets "api's production, called by web's production" from "http://api.internal/"
    And the name api.weft.test is not in the zone
    When I run `weft domains add api api.example.com`
    Then it fails with "api is private: it has no public address, so it can have no domain"

  Scenario: A private project's deployments name the address its networks reach, and no public one
    Given I ran `weft access private api on`
    When I run `weft deployments list api`
    Then it prints "http://api.internal"
    And it does not print "https://api.weft.test"
    When I run `weft projects get api`
    Then it prints "http://api.internal"

  Scenario: The app is told who called it, in a header it can check with the key it was given
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    And the server refreshes its routes
    When web's production calls "http://api.internal/"
    Then api was told web's production called it, for a minute, signed with its key

  Scenario: A caller a visitor makes up never reaches the app
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    And the server refreshes its routes
    When a visitor opens "api.weft.test/" saying it is web's production calling
    Then api was told nobody called it

  Scenario: A preview calls the same branch's preview
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    And I ran `weft deploy web --branch feature/cart` and `weft deploy api --branch feature/cart`, and the server took each job
    When the server refreshes its routes
    Then web's preview of feature/cart gets "api's preview of feature/cart, called by web's preview of feature/cart" from "http://api.internal/"

  Scenario: A preview with no partner is refused, unless its network lets previews reach production
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    And I ran `weft deploy web --branch feature/cart`, and the server took the job
    When the server refreshes its routes
    Then web's preview of feature/cart gets status 503 from "http://api.internal/", told "api has no preview of feature/cart, and shop keeps previews from production."
    When I run `weft networks previews-reach-production shop on`
    And the server refreshes its routes
    Then web's preview of feature/cart gets "api's production, called by web's preview of feature/cart" from "http://api.internal/"

  Scenario: A call wakes a frozen app
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    And the server refreshes its routes
    And api's production is frozen
    When web's production calls "http://api.internal/"
    Then the call is held while api wakes
    And web's production gets "api's production, called by web's production" from "http://api.internal/"

  Scenario: Taking a project out of a network cuts it off
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    And the server refreshes its routes
    When I run `weft networks remove shop web`
    And the server refreshes its routes
    Then web's production gets status 403 from "http://api.internal/", told "web shares no network with api."

  Scenario: Taking a project out of a network cuts it off while another app on its server does not listen
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    And the server refreshes its routes
    And admin's production crashed, and the server waits for it to listen again
    When I run `weft networks remove shop web`
    Then web's production comes to get status 403 from "http://api.internal/", told "web shares no network with api."
    And admin's production is still waited for, and listens once it is let

  Scenario: Networks are listed, shown and deleted
    Given I ran `weft networks create shop` and `weft networks add shop web api`
    When I run `weft networks list`
    Then it prints "shop  api, web"
    When I run `weft networks show shop`
    Then it prints "Previews reach only the same branch's previews."
    When I run `weft networks delete shop`
    Then it prints "Deleted the network shop: its projects no longer reach each other."

  Scenario: Across the team's servers, router to router
    Given a second server whose apps have networks of their own is connected
    And I ran `weft networks create shop` and `weft networks add shop web api`
    And api's production runs on the second server
    When both servers refresh their routes
    Then web's production gets "api's production, called by web's production" from "http://api.internal/"
    And a program on the first server that is not its router gets refused by the second server's router, saying it is web's production calling

  Scenario: An app that spreads calls from the other server as from its home
    Given a second server whose apps have networks of their own is connected
    And I ran `weft networks create shop` and `weft networks add shop web api`
    And api's production runs on the second server
    And web's production spreads to a third server
    When both servers refresh their routes
    Then web's production gets "api's production, called by web's production" from "http://api.internal/"
    And web's production on the third server gets "api's production, called by web's production" from "http://api.internal/"
    When web's spread on the third server is gone
    Then the second server's router takes no more calls from the third server, saying it is web's production calling

  Scenario: A server whose apps share its network gives them no private network
    Given a server whose apps run as plain processes is connected
    When I run `weft servers diagnose srv_2`
    Then it prints "runs apps as plain processes, so its apps cannot reach a private network"
    When I run `weft servers diagnose srv_1`
    Then it does not print "plain processes"

  Scenario: Related projects in vercel.json name the same branch's preview, as on Vercel
    Given the repository acme/web has a vercel.json whose relatedProjects names api
    And I ran `weft deploy api --branch feature/cart`, and the server took the job
    When I run `weft deploy web --branch feature/cart`, and the server takes the job
    Then web's preview of feature/cart was given VERCEL_RELATED_PROJECTS naming "feature-cart--api.preview.test" as api's preview and "api.weft.test" as its production
