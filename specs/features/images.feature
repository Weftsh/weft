Feature: Images optimised by the router
  A deployment whose vercel.json has `images` gets Vercel's image optimisation at /_vercel/image: its own
  images, and those from the hosts its remotePatterns allow, resized to one of its widths, in WebP for
  browsers that take it, and kept so each is made once (decisions 0022 and 0026). Nothing is ever fetched
  from a private address, whatever the patterns say.

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a photo, and this vercel.json:
      """
      {
        "buildCommand": "mkdir -p public && base64 -d photo.b64 > public/photo.png",
        "outputDirectory": "public",
        "images": {
          "sizes": [4, 640],
          "formats": ["image/webp"],
          "remotePatterns": [
            { "protocol": "https", "hostname": "images.example.com", "pathname": "/photos/**" },
            { "protocol": "http", "hostname": "169.254.169.254" }
          ]
        }
      }
      """
    And a server is connected
    And I ran `weft deploy shop`
    And the server took its next job

  Scenario: A browser that takes WebP gets the photo smaller, in WebP
    When a browser asks the router for "shop.weft.test/_vercel/image?url=/photo.png&w=4&q=75" taking "image/webp,*/*"
    Then it gets an image/webp image 4 pixels wide

  Scenario: Another browser gets it in the photo's own format
    When a browser asks the router for "shop.weft.test/_vercel/image?url=/photo.png&w=4" taking "image/png,*/*"
    Then it gets an image/png image 4 pixels wide

  Scenario: A width the deployment does not list is refused
    When a browser asks the router for "shop.weft.test/_vercel/image?url=/photo.png&w=300" taking "*/*"
    Then the router answers 400, saying "w must be one of this deployment's image sizes: 4, 640"

  Scenario: A photo from a host the deployment allows is optimised too
    When a browser asks the router for "shop.weft.test/_vercel/image?url=https://images.example.com/photos/remote.png&w=4" taking "image/webp,*/*"
    Then it gets an image/webp image 4 pixels wide

  Scenario: An image from anywhere else is refused
    When a browser asks the router for "shop.weft.test/_vercel/image?url=https://images.example.com/private/a.png&w=4" taking "*/*"
    Then the router answers 400, saying "url is not one this deployment's images.remotePatterns or images.domains allow"

  Scenario: Another host's page is never served from the deployment's address
    When a browser asks the router for "shop.weft.test/_vercel/image?url=https://images.example.com/photos/page.html&w=4" taking "*/*"
    Then the router answers 400, saying "Only PNG, JPEG and WebP images are taken from other hosts"

  Scenario: A pattern naming the cloud's metadata service reaches nothing private
    When a browser asks the router for "shop.weft.test/_vercel/image?url=http://169.254.169.254/latest/meta-data&w=4" taking "*/*"
    Then the router answers 403, saying "is a private or local address"
