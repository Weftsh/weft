import type { Metadata, Viewport } from "next";
import type { ReactNode } from "react";

import "./globals.css";
import { Analytics } from "../src/analytics-boot.tsx";
import { ErrorReporting } from "../src/error-reporting.tsx";

export const metadata: Metadata = {
  title: "Weft",
  description: "Your team's projects, deployments, variables and domains, on servers you bring.",
  robots: { index: false, follow: false },
};

export const viewport: Viewport = { width: "device-width", initialScale: 1 };

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <head>
        {/* The page's policy allows no inline style (decision 0120): this tells @ui-sdk to hand the browser its
            styles as constructed style sheets, which the policy allows, rather than as <style> elements. */}
        <meta property="csp-nonce" />
      </head>
      <body className="min-h-dvh font-sans antialiased">
        <ErrorReporting>
          <Analytics>{children}</Analytics>
        </ErrorReporting>
      </body>
    </html>
  );
}
