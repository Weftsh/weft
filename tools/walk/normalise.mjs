// What differs between two runs of the same code, and what is secret, each put as the kind of thing it is: `<token>`,
// `<time>`, `<commit>`. A recording holds nothing else in their place (normalise.test.mjs tries every secret Weft makes).
const RULES = [
  [/\u001b\[[0-9;]*m/g, ""],
  // What is known by its own name, before what is known by its shape alone: a key's letters may hold any shape.
  [/\bsha256[:-][A-Za-z0-9+/=]{40,}/g, "sha256:<hash>"],
  [/\bwbt_[A-Za-z0-9]{12,}/g, "wbt_<token>"],
  [/\b(w(?:ak|se|sa|mc)\d)\.[A-Za-z0-9_.-]{12,}/g, "$1.<key>"],
  [/\bwhsec_[A-Za-z0-9+/=]{8,}/g, "whsec_<secret>"],
  [/\b((?:__Host-)?weft_[a-z0-9_]+)=(?!<)[^;\s"',]+/g, "$1=<value>"],
  [/\bU2FsdGVkX1[A-Za-z0-9+/=]+(?:\s+[A-Za-z0-9+/=]{20,})*/g, "<sealed>"],
  [/weft-verify=[0-9a-f]+/g, "weft-verify=<value>"],
  [/\bgh[os]_[A-Za-z0-9]{20,}/g, "gh_<token>"],
  [/ssh-ed25519 [A-Za-z0-9+/=]+/g, "ssh-ed25519 <key>"],
  [/SHA256:[A-Za-z0-9+/=]{20,}/g, "SHA256:<fingerprint>"],
  [/-----BEGIN ([A-Z ]+)-----[\s\S]*?-----END \1-----/g, "<pem $1>"],
  [/((?:[?&]|&amp;)(?:grant|link|token|state|code|challenge|code_challenge|code_verifier|X-Amz-[A-Za-z-]+|sig|nonce)=)[^&\s"'<>)]+/g, "$1<value>"],
  // The same in a field of a page's form.
  [/(\bname="(?:grant|link|token|state|code|challenge|code_challenge|code_verifier|nonce)" value=")[^"]+/g, "$1<value>"],
  // The same in an address that is itself part of another.
  [/\b((?:state|code|challenge|code_challenge|code_verifier)%(?:25)*3D)[A-Za-z0-9_-]+/g, "$1<value>"],
  [/\beyJ[A-Za-z0-9_-]{10,}(\.[A-Za-z0-9_-]+){0,2}/g, "<jwt>"],
  // Hashes, before a time is looked for: one may end in what reads as one (`...5s=`).
  [/\b[0-9a-f]{40,64}\b/g, "<hash>"],
  // Ids: a prefix, then what is made up for each; one may be within another's name, as in a webhook's message id.
  [/(?:\b|(?<=\bmsg_[a-z_]{1,40}_)|(?<=\bweft_asked_))(asked|dep|rev|prj|job|bgj|srv|run|shl|byp|tok|bpt|up|upl|upd|req|net|usr|ses|evt|mov|rpt|rep|acc|cld|del|crn|img|abr|abuse|key|team|ins|msg|wmc|req|ntw|dom|cert|fbk|fb|pat|agt|atk|apt|whook)_(?!(?:default|browser|dev|a|b|c)\b)(?:[a-z0-9]{16}|(?=[a-z0-9]*\d)[a-z0-9]{8,})(?![a-z0-9])/g, "$1_<id>"],
  [/(_<id>)_\d{13}\b/g, "$1_<ms>"],
  // Stripe's stand-in counts what it makes, an event's among them.
  [/\b(cs|cus|sub|evt|bps|in|si|di|cbt)_test_\d+\b/g, "$1_test_<n>"],
  [/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/g, "<uuid>"],
  // The eight characters of a project's id in its free host (decision 0195): seven digits and an `s` are no time.
  [/-[a-z0-9]{8}(?=\.(?:preview\.)?weft\.localhost)/g, "-<scope>"],
  // Times.
  [/\b\d{4}-\d\d-\d\d[T ]\d\d:\d\d(:\d\d(\.\d+)?)?( ?UTC|Z|[+-]\d\d:?\d\d)?/g, "<time>"],
  [/\b(Mon|Tue|Wed|Thu|Fri|Sat|Sun), \d\d \w{3} \d{4} \d\d:\d\d:\d\d GMT/g, "<time>"],
  [/\b\d{1,2} (January|February|March|April|May|June|July|August|September|October|November|December|Jan|Feb|Mar|Apr|Jun|Jul|Aug|Sep|Oct|Nov|Dec) \d{4}\b/g, "<date>"],
  [/\b\d{4}-\d\d-\d\d\b/g, "<date>"],
  [/\b\d\d:\d\d(:\d\d(\.\d+)?)?( UTC)?\b/g, "<clock>"],
  [/\b1[789]\d{11}\b/g, "<ms>"],
  [/\b1[789]\d{8}\b/g, "<s>"],
  [/\b(less than a minute|a minute|an hour|\d+ (second|minute|hour|day)s?) ago\b/g, "<ago>"],
  [/\b(just now|moments ago)\b/g, "<ago>"],
  [/(\baudited \d+ packages?) in \d+(\.\d+)?m?s\b/g, "$1 in <a while>"],
  [/\bin (less than a minute|a minute|\d+ (second|minute|hour)s?)\b/g, "in <a while>"],
  // Work so far, a span a page counts up, and how long a cookie or an answer's wait still has.
  [/\b\d+[hm] \d+[ms]\b/g, "<a while>"],
  [/\b\d+[smhd] ago\b/g, "<ago>"],
  [/<ago> {2,}/g, "<ago>  "],
  [/\b(Max-Age=)\d+/g, "$1<n>"],
  [/\b(retry-after: )\d+/g, "$1<n>"],
  // How long the control plane says an answer took (timing.rs); how many statements it ran is an answer, and stays.
  [/(\bserver-timing: total;dur=)\d+\.\d(, db;dur=)\d+\.\d(?=;desc="\d+ statements")/g, "$1<n>$2<n>"],
  [/\b\d+(\.\d+)?\s?(ms|µs)\b/g, "<n> ms"],
  [/\b\d+(\.\d+)?\s?s\b/g, "<n> s"],
  [/\b\d+(\.\d+)? seconds?\b/g, "<n> seconds"],
  [/(\\?"(?:seq|next|millis|expires_in|freezes_in_seconds)\\?": ?)\d+/g, "$1<n>"],
  // How full the disk of the machine it is walked on is.
  [/("(?:space|files)_used_percent": ?)\d+/g, "$1<n>"],
  [/\b(disk (?:is )?)\d+(?=% full\b)/g, "$1<n>"],
  [/\b\d+(?=% of the disk's inodes used\b)/g, "<n>"],
  // Which of a server's apps are idle just then is by when each was last asked; how many it has is not.
  [/(?<=; )\d+ (?:running|idle)(?:, \d+ idle)?(?=[;,])/g, (states) => `<${states.match(/\d+/g).reduce((sum, n) => sum + Number(n), 0)} running or idle>`],
  // What a build runs on: whether its server had it already is by who built there before, srv_a being every area's, and
  // which Node of a major is the newest is by the day.
  [/\bNode (\d+)\.\d+\.\d+(?=, (?:fetched from [a-z.]+|kept on this server)(?:$|["\\\s]))/gm, "Node $1.<n>"],
  [/(\bNode \d+\.<n>|\b[A-Z]?[a-z]+ \d+\.\d+\.\d+|'s system, \S+), (?:fetched from [a-z.]+[a-z]|kept on this server|pulled)(?=$|["\\\s])/gm, "$1, <fetched or kept>"],
  // What an archive packs to, whose bytes hold the time of each file.
  [/\b(Packed \d+ files?) \([^)]*\)/g, "$1 (<size>)"],
  // A webhook's deliveries are counted for every team together, and the walk's are at work side by side.
  [/("id": ?)\d+(?=,\s*"event": ?")/g, "$1<n>"],
  // What the control plane calls the secret key it was started with: eight characters of its hash.
  [/\b(secret key |key before, )[0-9a-f]{8}\b/g, "$1<key>"],
  // Commits, ports, and the stand-in cloud's addresses, which it hands out in the order it is asked.
  [/\b203\.0\.113\.\d+ \(\d+\)/g, "203.0.113.<n> (<n>)"],
  [/("machine": "|"ipv4": "203\.0\.113\.)\d+"/g, '$1<n>"'],
  [/\bWaiting on \d+/g, "Waiting on <port>"],
  [/([?&]port=)\d+/g, "$1<port>"],
  [/\b(x-amzn-requestid: )\w+/g, "$1<id>"],
  [/@[0-9a-f]{7,12}\b(?![\w.-])/g, "@<commit>"],
  [/\b(?=[0-9a-f]*\d)(?=[0-9a-f]*[a-f])[0-9a-f]{12,39}\b/g, "<hex>"],
  [/((?:127\.0\.0\.\d+|localhost|::1\]?):)(?!4700|8080|8443|5353|4790|4701|4708)\d{4,5}\b/g, "$1<port>"],
];
// `\b` is no start behind a sign written `%3D`, whose own last letter reads as part of the word: in an address that is
// itself part of another, once or more, each rule that looks for a word's start starts there too.
const START = String.raw`(?:\b|(?<=%(?:25)*[0-9A-Fa-f]{2}))`;
const EVERYWHERE = RULES.map(([pattern, by]) => [new RegExp(pattern.source.replace(/^(\(\?:)?\\b/, (_, group = "") => group + START), pattern.flags), by]);
const places = [["<tree>", process.env.WALK_TREE], ["<out>", process.env.WALK_OUT]].filter(([, at]) => at);
const extra = [];
/** One more thing to normalise, for an area that knows what it made up. */
export const also = (pattern, by) => extra.push([pattern, by]);
export function normalise(text) {
  let said = String(text);
  for (const [name, at] of places) said = said.replaceAll(at, name);
  // A person's referral code is ten letters and digits, told apart from a word only by the link that holds it.
  for (const code of new Set([...said.matchAll(/weft\.sh\/r\/([a-z0-9]{10})\b/g)].map((m) => m[1]))) said = said.replaceAll(code, "<referral code>");
  for (const [pattern, by] of [...extra, ...EVERYWHERE]) said = said.replace(pattern, by);
  return said;
}

