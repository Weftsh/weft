// A static export (decision 0042): the control plane serves `out/` from WEFT_DASHBOARD_DIR, so the dashboard
// needs no server of its own. Pages are folders (`/project/`), and which project or tab is in the query string.
/** @type {import("next").NextConfig} */
export default {
  output: "export",
  trailingSlash: true,
  images: { unoptimized: true },
  transpilePackages: ["@weft/ui", "@weft/sdk"],
  poweredByHeader: false,
  devIndicators: false,
};
