// HTTP healthcheck probe builder: curl snippet and Weft/platform.json-oriented config.

export interface HealthcheckInput {
  method: "GET" | "HEAD";
  path: string;
  expected_status: number;
  timeout_seconds: number;
  host?: string;
  /** Five-field cron from the left pane; defaults to every 5 minutes. */
  schedule?: string;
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

function shellQuote(value: string): string {
  return `'${value.replace(/'/g, `'\\''`)}'`;
}

/** Build curl and Weft-oriented healthcheck snippets from probe settings. */
export function buildHealthcheck(input: HealthcheckInput): HealthcheckResult {
  const path = normalizePath(input.path);
  const host = (input.host?.trim() || "https://app.example.com").replace(/\/$/, "");
  const url = `${host}${path}`;
  const timeout = Math.min(120, Math.max(1, Math.round(input.timeout_seconds)));
  const status = Math.min(599, Math.max(100, Math.round(input.expected_status)));
  const method = input.method === "HEAD" ? "HEAD" : "GET";
  const schedule = (input.schedule?.trim() || "*/5 * * * *").replace(/\s+/g, " ");

  const quotedUrl = shellQuote(url);
  const curl =
    method === "HEAD"
      ? `curl -sS -o /dev/null -w '%{http_code}\\n' -I --max-time ${timeout} ${quotedUrl}`
      : `curl -sS -o /dev/null -w '%{http_code}\\n' --max-time ${timeout} ${quotedUrl}`;

  const platform = {
    $schema: "https://weft.sh/schema/platform.json",
    crons: [
      {
        path,
        schedule,
      },
    ],
  };

  const notes = [
    `Probe ${method} ${path}; treat any status other than ${status} as failure.`,
    `Timeout ${timeout}s — keep health handlers cheaper than this.`,
    `Path cron schedule "${schedule}" GETs ${path} on production (or use an external uptime check).`,
  ];

  return {
    path,
    curl,
    platform_json: `${JSON.stringify(platform, null, 2)}\n`,
    notes,
  };
}
