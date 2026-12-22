// HTTP healthcheck probe builder: curl snippet and Weft/platform.json-oriented config.

export interface HealthcheckInput {
  method: "GET" | "HEAD";
  path: string;
  expected_status: number;
  timeout_seconds: number;
  host?: string;
}

export interface HealthcheckResult {
  path: string;
  curl: string;
  platform_json: string;
  notes: string[];
}

function normalizePath(path: string): string {
  const trimmed = path.trim() || "/health";
  return trimmed.startsWith("/") ? trimmed : `/${trimmed}`;
}

/** Build curl and Weft-oriented healthcheck snippets from probe settings. */
export function buildHealthcheck(input: HealthcheckInput): HealthcheckResult {
  const path = normalizePath(input.path);
  const host = (input.host?.trim() || "https://app.example.com").replace(/\/$/, "");
  const url = `${host}${path}`;
  const timeout = Math.min(120, Math.max(1, Math.round(input.timeout_seconds)));
  const status = Math.min(599, Math.max(100, Math.round(input.expected_status)));
  const method = input.method === "HEAD" ? "HEAD" : "GET";

  const curl =
    method === "HEAD"
      ? `curl -sS -o /dev/null -w '%{http_code}\\n' -I --max-time ${timeout} ${url}`
      : `curl -sS -o /dev/null -w '%{http_code}\\n' --max-time ${timeout} ${url}`;

  const platform = {
    $schema: "https://weft.sh/schema/platform.json",
    crons: [
      {
        path,
        schedule: "*/5 * * * *",
      },
    ],
    // Hint for operators: Weft path crons GET the path on the production host.
    notes: `Path cron GETs ${path} on production. Expect HTTP ${status} within ${timeout}s.`,
  };

  const notes = [
    `Probe ${method} ${path}; treat any status other than ${status} as failure.`,
    `Timeout ${timeout}s — keep health handlers cheaper than this.`,
    "On Weft, prefer a path cron (vercel.json / platform.json) that hits your /health on a schedule, or an external uptime check against the production URL.",
  ];

  return {
    path,
    curl,
    platform_json: `${JSON.stringify(
      {
        $schema: platform.$schema,
        crons: platform.crons,
      },
      null,
      2,
    )}\n`,
    notes,
  };
}
