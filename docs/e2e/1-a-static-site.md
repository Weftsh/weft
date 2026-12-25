# 1. A static site

```sh
$W projects create site --repo acme/site && $W deploy site && ready site
r site.weft.localhost / -i                 # 200, x-weft-e2e: site, "site v1"
r site.weft.localhost /about               # the about page (clean URLs)
r site.weft.localhost /old -i              # 308 to /about; /about.html also 308s to /about
r site.weft.localhost "/_vercel/image?url=%2Fphoto.png&w=64&q=75" -H "Accept: image/webp" -D - -o /dev/null
                                           # 200 image/webp; w=65 (not in images.sizes) is 400
```

## Last run

- Date: 2026-12-02
- Flow: A static site: deploy, clean URLs, redirects, headers, image optimisation
- Result: Pass
