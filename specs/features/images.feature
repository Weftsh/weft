Feature: Images optimised by the router
  A deployment whose vercel.json has `images` gets Vercel's image optimisation at /_vercel/image: its own
  images, resized to one of its widths, in WebP for browsers that take it, and kept so each is made once
  (decision 0022).

  Background:
    Given the control plane is running
    And I ran `weft projects create shop --repo acme/shop`
    And the repository acme/shop has a photo, and this vercel.json:
      """
      {
        "buildCommand": "mkdir -p public && base64 -d photo.b64 > public/photo.png",
        "outputDirectory": "public",
        "images": { "sizes": [4, 640], "formats": ["image/webp"] }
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
