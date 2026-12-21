use super::{problems_in, shape};
use std::path::Path;

#[test]
fn clean_quoted_strings_and_template_delimiters_pass() {
    let text = r#"
export const HOME = {
  lead: "Push to GitHub, get a URL.",
  note: 'No card until your first app is live',
  code: `  "rewrites": [{
    "source": "/blog/:slug"
  }],`,
};
"#;
    assert_eq!(problems_in("content.ts", text), Vec::<String>::new());
}

#[test]
fn jsdoc_and_line_comments_with_backticks_are_allowed() {
    // Verbatim shapes from content.ts: JSDoc backticks on lines 21, 24, 329.
    let text = r#"
/** The picture a shared link shows, drawn from these words by `pnpm share-image` (scripts/share-image.mjs). */
/** Where links point; each can be set at build time (see `config.ts`). */
/**
 * A/B tests run on PostHog feature flags. A flag's payload `{"text": "..."}` replaces the words of every
 * element tagged with it.
 */
// Also fine: `weft deploy` in a line comment.
export const X = "ok";
"#;
    assert_eq!(problems_in("content.ts", text), Vec::<String>::new());
}

#[test]
fn multi_line_template_literal_delimiters_are_allowed() {
    let text = r#"
      {
        code: `  "crons": [{
    "path": "/api/digest",
    "schedule": "0 8 * * *"
  }],`,
        note: "Called at 08:00 UTC",
      },
"#;
    assert_eq!(problems_in("content.ts", text), Vec::<String>::new());
}

#[test]
fn single_quoted_string_with_markdown_backtick_is_rejected() {
    // Verbatim PR #88 Round 2 shape: Markdown inline code in a prose string (open + close ticks).
    let text = "  body: 'A workflow (`.github/workflows/deploy-weft.yml`) deploys.',\n";
    let bad = problems_in("content-starter.ts", text);
    assert_eq!(bad.len(), 2, "{bad:?}");
    assert!(bad[0].contains("content-starter.ts:1:"), "{bad:?}");
    assert!(bad.iter().all(|p| p.contains("Markdown backtick")), "{bad:?}");
    assert!(bad[0].contains("<code>"), "{bad:?}");
}

#[test]
fn double_quoted_string_with_markdown_backticks_is_rejected() {
    // Verbatim PR #88 deployCi prose before the fix.
    let text = r#"
  deployCi:
    "A pre-wired GitHub Actions workflow (`.github/workflows/deploy-weft.yml`) deploys to Weft with a `WEFT_TOKEN` secret and optional `WEFT_API_URL`.",
"#;
    let bad = problems_in("web/site/src/content-starter.ts", text);
    assert!(bad.len() >= 3, "{bad:?}");
    assert!(bad.iter().all(|p| p.contains("Markdown backtick")), "{bad:?}");
    assert!(bad[0].contains("content-starter.ts:3:"), "{bad:?}");
}

#[test]
fn escaped_backtick_in_a_double_quoted_string_is_rejected() {
    let text = "  body: \"uses \\`WEFT_TOKEN\\` in prose\",\n";
    let bad = problems_in("content.ts", text);
    assert_eq!(bad.len(), 2, "{bad:?}");
    assert!(bad.iter().all(|p| p.contains("\"…\"")), "{bad:?}");
}

#[test]
fn escaped_backticks_inside_template_literals_are_rejected() {
    // Four escaped ticks: open/close around the workflow path and around WEFT_TOKEN.
    let text = r#"
  deployCi: `A workflow (\`.github/workflows/deploy-weft.yml\`) with \`WEFT_TOKEN\`.`,
"#;
    let bad = problems_in("content-starter.ts", text);
    assert_eq!(bad.len(), 4, "{bad:?}");
    assert!(bad.iter().all(|p| p.contains("template")), "{bad:?}");
}

#[test]
fn backticks_inside_template_interpolation_strings_are_rejected() {
    let text = r#"
  body: `hello ${'bad ` tick'} world`,
  other: `ok ${"also ` bad"} done`,
"#;
    let bad = problems_in("content.ts", text);
    assert_eq!(bad.len(), 2, "{bad:?}");
    assert!(bad.iter().any(|p| p.contains("'…'")), "{bad:?}");
    assert!(bad.iter().any(|p| p.contains("\"…\"")), "{bad:?}");
}

#[test]
fn unmatched_quote_in_a_comment_does_not_flip_string_parity() {
    // Parser-boundary: a `"` inside a comment must not make the rest of the file look quoted.
    let text = r#"
// note: "open quote in comment
export const ok = "clean";
/* also " unmatched */
export const still = 'fine';
"#;
    assert_eq!(problems_in("content.ts", text), Vec::<String>::new());
}

#[test]
fn repo_content_files_pass_the_prose_gate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert_eq!(shape(&root), Vec::<String>::new(), "{:?}", shape(&root));
}
