// weft.sh: static pages, the stylesheet inlined (no render-blocking request), URLs without trailing
// slashes, each page a directory with an index.html (which the Weft router serves at the bare path).
import { defineConfig } from "astro/config";
import sitemap from "@astrojs/sitemap";

export default defineConfig({
  site: "https://weft.sh",
  output: "static",
  trailingSlash: "never",
  build: { format: "directory", inlineStylesheets: "always" },
  integrations: [sitemap()],
});
