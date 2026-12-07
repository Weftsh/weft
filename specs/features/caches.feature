Feature: Image and page caches in the team's bucket
  With a bucket connected, what an app keeps in its image and page caches on its server goes to the team's bucket
  too, once a minute: the router's optimised images, and Next.js's own optimised images, fetch cache and the pages it
  renders again. A server that takes an app's build from the bucket takes its caches with it before the app starts, so
  an image is made once and a page rendered again on one server is the page the next one serves (decision 0106).

  Background:
    Given the control plane is running
    And a bucket "acme-weft" that the key "AKIAACME" opens with the secret "s3cr3t-acme"
    And I ran `weft storage connect --endpoint https://s3.eu-central-1.amazonaws.com --region eu-central-1 --bucket acme-weft --access-key-id AKIAACME` with the secret "s3cr3t-acme"
    And I ran `weft projects create shop --repo acme/shop`

  Scenario: An image optimised on one server is not made again on the next
    Given the repository acme/shop has a photo, and this vercel.json:
      """
      {
        "buildCommand": "mkdir -p public && base64 -d photo.b64 > public/photo.png",
        "outputDirectory": "public",
        "images": { "sizes": [4], "formats": ["image/webp"] }
      }
      """
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the bucket "acme-weft" comes to hold shop's build
    When a browser asks the router for "shop.weft.test/_vercel/image?url=/photo.png&w=4&q=75" taking "image/webp,*/*"
    Then it gets an image/webp image 4 pixels wide
    When a minute later the server takes its next turn
    Then the bucket "acme-weft" comes to hold 1 file of shop's image cache
    When the server starts again with a new data folder
    And the server takes its next job
    Then the server holds 1 optimised image of shop's, from the bucket
    When I run `weft logs shop`
    Then it prints "took its caches from the team's bucket: 1 file"

  Scenario: A page rendered again on one server is the page the next one serves
    Given the repository acme/shop is an app that renders its page again on every request
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    And the bucket "acme-weft" comes to hold shop's build
    Then the router on that server answers "shop.weft.test/" with "rendered 1 times"
    When a minute later the server takes its next turn
    Then the bucket "acme-weft" comes to hold shop's rendered page "index.html"
    When the server starts again with a new data folder
    And the server takes its next job
    Then the router on that server answers "shop.weft.test/" with "rendered 2 times"
    When I run `weft logs shop`
    Then it prints "took its caches from the team's bucket: 1 file"

  Scenario: A cache file that leads out of the app's folder is never sent
    Given the repository acme/shop is an app that renders its page again on every request, beside a link to "/etc/hostname"
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job
    Then the router on that server answers "shop.weft.test/" with "rendered 1 times"
    When a minute later the server takes its next turn
    Then the bucket "acme-weft" comes to hold shop's rendered page "index.html"
    And the bucket "acme-weft" holds no rendered page "leak.html" of shop's
