// Client-side .env validator and secrets linter. Pure: never uploads.

export type LintSeverity = "error" | "warning" | "info";

export interface LintIssue {
  severity: LintSeverity;
  line: number;
  key?: string;
  message: string;
}

export interface EnvEntry {
  line: number;
  key: string;
  value: string;
  quoted: boolean;
  raw: string;
}

export interface LintResult {
  entries: EnvEntry[];
  issues: LintIssue[];
  weft_commands: string[];
  summary: { errors: number; warnings: number; infos: number; keys: number };
}

const WEAK_DEFAULTS = new Set([
  "password",
  "secret",
  "changeme",
  "change-me",
  "test",
  "testing",
  "example",
  "todo",
  "replace-me",
  "123456",
  "admin",
  "root",
]);

const SECRET_KEY = /(SECRET|TOKEN|PASSWORD|PASSWD|API[_-]?KEY|PRIVATE[_-]?KEY|AUTH|CREDENTIAL|SESSION|JWT|SIGNING)/i;

const LEAKED_PATTERNS: { name: string; re: RegExp }[] = [
  { name: "AWS access key", re: /\bAKIA[0-9A-Z]{16}\b/ },
  { name: "GitHub PAT", re: /\bgh[pousr]_[A-Za-z0-9_]{20,}\b/ },
  { name: "Slack token", re: /\bxox[baprs]-[A-Za-z0-9-]{10,}\b/ },
  { name: "Stripe live secret", re: /\bsk_live_[A-Za-z0-9]{16,}\b/ },
  { name: "Stripe test secret", re: /\bsk_test_[A-Za-z0-9]{16,}\b/ },
  { name: "OpenAI key", re: /\bsk-[A-Za-z0-9]{20,}\b/ },
  { name: "private key block", re: /BEGIN (RSA |EC |OPENSSH )?PRIVATE KEY/ },
];

const MIN_SECRET_LEN: Record<string, number> = {
  SESSION_SECRET: 32,
  SECRET_KEY: 32,
  JWT_SECRET: 32,
  NEXTAUTH_SECRET: 32,
  APP_KEY: 32,
};

function shellQuote(value: string): string {
  if (value === "") return "''";
  if (/^[A-Za-z0-9_./:@%+=,-]+$/.test(value)) return value;
  return `'${value.replace(/'/g, `'\\''`)}'`;
}

function parseLine(line: string, lineNo: number): EnvEntry | { empty: true } | { issue: LintIssue } {
  const trimmed = line.trim();
  if (!trimmed || trimmed.startsWith("#")) return { empty: true };
  if (/^\s*export\s+/.test(line)) {
    return {
      issue: {
        severity: "warning",
        line: lineNo,
        message: "Drop export — Weft and most .env loaders do not need it.",
      },
    };
  }
  const eq = trimmed.indexOf("=");
  if (eq <= 0) {
    return {
      issue: {
        severity: "error",
        line: lineNo,
        message: "Expected KEY=value.",
      },
    };
  }
  const key = trimmed.slice(0, eq).trim();
  let value = trimmed.slice(eq + 1);
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(key)) {
    return {
      issue: {
        severity: "error",
        line: lineNo,
        key,
        message: "Key must match [A-Za-z_][A-Za-z0-9_]*.",
      },
    };
  }
  let quoted = false;
  if (
    (value.startsWith('"') && value.endsWith('"') && value.length >= 2) ||
    (value.startsWith("'") && value.endsWith("'") && value.length >= 2)
  ) {
    quoted = true;
    value = value.slice(1, -1);
  } else if (value.startsWith('"') || value.startsWith("'")) {
    return {
      issue: {
        severity: "error",
        line: lineNo,
        key,
        message: "Unclosed quote in value.",
      },
    };
  }
  return { line: lineNo, key, value, quoted, raw: line };
}

/** Lint a .env document entirely in-memory. */
export function lintEnv(text: string, project?: string): LintResult {
  const issues: LintIssue[] = [];
  const entries: EnvEntry[] = [];
  const seen = new Map<string, number>();
  const lines = text.replace(/\r\n/g, "\n").split("\n");

  lines.forEach((line, index) => {
    const lineNo = index + 1;
    const parsed = parseLine(line, lineNo);
    if ("empty" in parsed) return;
    if ("issue" in parsed) {
      issues.push(parsed.issue);
      return;
    }
    const prev = seen.get(parsed.key);
    if (prev !== undefined) {
      issues.push({
        severity: "error",
        line: lineNo,
        key: parsed.key,
        message: `Duplicate key (first seen on line ${prev}).`,
      });
    } else {
      seen.set(parsed.key, lineNo);
    }
    entries.push(parsed);

    if (!parsed.quoted && /[\s#]/.test(parsed.value)) {
      issues.push({
        severity: "warning",
        line: lineNo,
        key: parsed.key,
        message: "Value has spaces or # without quotes — wrap it in double quotes.",
      });
    }
    if (!parsed.quoted && /[$`]/.test(parsed.value)) {
      issues.push({
        severity: "warning",
        line: lineNo,
        key: parsed.key,
        message: "Unquoted $ or backtick may expand unexpectedly — quote the value.",
      });
    }

    if (parsed.value === "") {
      issues.push({
        severity: "warning",
        line: lineNo,
        key: parsed.key,
        message: "This key has no value, and weft env set needs one, so there is no command for it.",
      });
    }

    for (const pattern of LEAKED_PATTERNS) {
      if (pattern.re.test(parsed.value) || pattern.re.test(parsed.raw)) {
        issues.push({
          severity: "error",
          line: lineNo,
          key: parsed.key,
          message: `Looks like a live ${pattern.name} — rotate it and keep secrets out of git.`,
        });
      }
    }

    const minLen = MIN_SECRET_LEN[parsed.key];
    if (minLen && parsed.value.length < minLen) {
      issues.push({
        severity: "error",
        line: lineNo,
        key: parsed.key,
        message: `${parsed.key} should be at least ${minLen} characters (got ${parsed.value.length}).`,
      });
    } else if (SECRET_KEY.test(parsed.key)) {
      if (parsed.value.length > 0 && parsed.value.length < 16) {
        issues.push({
          severity: "warning",
          line: lineNo,
          key: parsed.key,
          message: `Secret-looking key is only ${parsed.value.length} characters — prefer 32+ random bytes.`,
        });
      }
      if (WEAK_DEFAULTS.has(parsed.value.toLowerCase())) {
        issues.push({
          severity: "error",
          line: lineNo,
          key: parsed.key,
          message: "Weak placeholder secret — generate a random value before deploy.",
        });
      }
    }
  });

  // After every line is parsed: production env + test-like values elsewhere (order-independent).
  const prodEnv = entries.find((e) => /^(NODE_ENV|APP_ENV|ENVIRONMENT)$/i.test(e.key) && /prod/i.test(e.value));
  if (prodEnv && entries.some((e) => /test|example|changeme/i.test(e.value))) {
    issues.push({
      severity: "warning",
      line: prodEnv.line,
      key: prodEnv.key,
      message: "Production env with test-like values elsewhere in this file.",
    });
  }

  const keys = new Set(entries.map((e) => e.key));
  if (!keys.has("DATABASE_URL") && !keys.has("POSTGRES_URL")) {
    issues.push({
      severity: "info",
      line: 0,
      message: "No DATABASE_URL (or POSTGRES_URL) — fine for static sites; apps with a DB usually need one.",
    });
  }
  if (!keys.has("PORT")) {
    issues.push({
      severity: "info",
      line: 0,
      message: "No PORT — Weft injects PORT for web processes; set it only if you must pin one.",
    });
  }
  if (keys.has("PORT")) {
    const port = entries.find((e) => e.key === "PORT")!;
    const n = Number(port.value);
    if (!Number.isInteger(n) || n < 1 || n > 65535) {
      issues.push({
        severity: "error",
        line: port.line,
        key: "PORT",
        message: "PORT must be an integer from 1 to 65535.",
      });
    }
  }

  // Matches `EnvCommand::Set`: `weft env set <project> <key> [value]` (no --project / KEY=VALUE).
  const projectArg = shellQuote(project?.trim() || "<project>");
  // It refuses a new variable with an empty value.
  const weft_commands = entries
    .filter((entry) => entry.value !== "")
    .map((entry) => `weft env set ${projectArg} ${entry.key} ${shellQuote(entry.value)}`);

  const summary = {
    errors: issues.filter((i) => i.severity === "error").length,
    warnings: issues.filter((i) => i.severity === "warning").length,
    infos: issues.filter((i) => i.severity === "info").length,
    keys: entries.length,
  };

  return { entries, issues, weft_commands, summary };
}

export const ENV_EXAMPLE = `# Example — never paste production secrets into a ticket
NODE_ENV=production
PORT=3000
DATABASE_URL=postgres://app:secret@db:5432/app
SESSION_SECRET=short
STRIPE_SECRET_KEY=sk_test_replace_me
DUPLICATE=one
DUPLICATE=two
UNQUOTED=value with spaces
`;
