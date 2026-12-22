// Commands a visitor copies from a tool: written so the CLI takes each one as it is, and so a paste of them all is
// safe. The rules are the domain's own (`crates/domain/src/env.rs`, `names.rs`, `project.rs`); a command that breaks
// one is refused by the control plane after the visitor has already run the ones before it.

/** What stands for the visitor's repository until they name it: `weft projects create` asks for one. */
export const REPO_PLACEHOLDER = "owner/repo";

const NAME_CHARS = 30;

/** `value` as a POSIX shell reads it back, in quotes only where it needs them. */
export function shellQuote(value: string): string {
  if (/^[A-Za-z0-9_./:@%+=,-]+$/.test(value)) return value;
  return `'${value.replaceAll("'", `'\\''`)}'`;
}

/** The commands as one paste. Each line but the last ends in `&&`, so a shell reads them all before it runs the first:
 *  one that asks for its value on standard input is given what the visitor types, never the next line of the paste,
 *  and one that fails stops those after it. */
export function inOnePaste(commands: readonly string[]): string {
  return commands.join(" &&\n");
}

/** `text` as a project's name (lowercase letters, digits and single hyphens, a letter first, 30 at most), or none
 *  where no letter or digit is left of it. A private network's name follows the same rule. */
export function projectName(text: string): string | undefined {
  const plain = text
    .slice(0, 200)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  if (!plain) return undefined;
  const named = /^[a-z]/.test(plain) ? plain : `app-${plain}`;
  return named.slice(0, NAME_CHARS).replace(/-$/, "");
}

/** The `owner/name` that `text` names, as itself or as its address on GitHub, or none. */
export function repository(text: string): string | undefined {
  const [owner, name, ...more] = text
    .trim()
    .replace(/^(https:\/\/github\.com\/|git@github\.com:)/, "")
    .replace(/\/$/, "")
    .replace(/\.git$/, "")
    .split("/");
  const owned = /^[A-Za-z0-9]([A-Za-z0-9-]{0,37}[A-Za-z0-9])?$/.test(owner ?? "");
  const named = /^[A-Za-z0-9_.-]{1,100}$/.test(name ?? "") && name !== "." && name !== "..";
  return more.length === 0 && owned && named ? `${owner}/${name}` : undefined;
}

/** Why Weft would refuse a variable of this name, in words, or none where it takes it. */
export function refusedVariable(name: string): string | undefined {
  if (name === "PORT") return "Weft sets it itself, to the port it sends requests to";
  if (name.startsWith("WEFT_")) return "names that start with `WEFT_` are Weft's own";
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) return "a name is letters, digits and `_`, and starts with no digit";
  if (name.length > 256) return "a name is at most 256 characters";
  return undefined;
}

/** The name says its value is a secret, or the value itself carries a password (`postgres://app:pass@db`). Good for
 *  words about a secret only: no list of names is whole, so what may be shown is `harmless`'s to say. */
export function looksSecret(name: string, value: string): boolean {
  return (
    /SECRET|TOKEN|PASSW|PASSPHRASE|_KEY|APIKEY|PRIVATE|CREDENTIAL|_DSN|SALT|(PASS|PWD)($|_)|AUTH$|AUTHORIZATION/i.test(
      name,
    ) || /:\/\/[^\s/@]{0,512}:[^\s/@]{0,512}@/.test(value.slice(0, 4_096))
  );
}

const PLAIN =
  /^(true|false|yes|no|on|off|\d{1,5}|production|development|staging|test|trace|debug|info|warn|warning|error|utc)$/i;
/** Addresses with no name, password or query in them, and no path but a few short words: a longer one may be a key. */
const ADDRESSES = /^(https?:\/\/[a-z0-9_.-]{1,253}(:\d{1,5})?(\/(v\d{1,2}|[a-z]{1,12})){0,3}\/?(,(?=h)|$)){1,20}$/i;

/** This value can stand on a command line, where a shell's history keeps it: a switch, a small number, a word every app
 *  uses or a plain address, under a name that says nothing else. Everything not known to be harmless is asked for. */
export function harmless(name: string, value: string): boolean {
  return value.length <= 1_000 && !looksSecret(name, value) && (PLAIN.test(value) || ADDRESSES.test(value));
}
