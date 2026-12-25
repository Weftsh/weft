use super::*;

/// What the dashboard's sheet said of its font when it drew `srv_2pkzsj58x0phw712` with a multiplication sign (#967),
/// word for word.
const DASHBOARDS: &str = r#"@import "tailwindcss";
@theme inline {
  --font-sans: ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;
}
@layer base {
  body {
    overflow-wrap: anywhere;
  }
}
"#;

/// And the sheet of the pages a chat shows.
const IN_CHATS: &str = r#":root {
  --sans: system-ui, -apple-system, "Segoe UI", sans-serif;
}
body {
  margin: 0; padding: 16px; background: var(--paper); color: var(--ink-soft);
  font: 400 15px/1.55 var(--sans); -webkit-font-smoothing: antialiased;
}
select, input {
  border-radius: 8px; background: var(--paper); color: var(--ink); font: inherit;
}
button {
  font: 500 15px/1.2 var(--sans); cursor: pointer;
}
"#;

const TURNED_OFF: &str = "font-variant-ligatures: no-contextual;";

fn lines(sheet: &str) -> Vec<usize> {
    left_on(sheet).into_iter().map(|(line, _)| line).collect()
}

#[test]
fn refuses_the_two_sheets_that_let_an_x_be_drawn_as_a_multiplication_sign() {
    assert_eq!(lines(DASHBOARDS), [3]);
    assert_eq!(lines(IN_CHATS), [6, 12, 2]);
}

#[test]
fn takes_them_once_they_turn_the_alternates_off() {
    let dashboards = DASHBOARDS.replace("anywhere;", &format!("anywhere; {TURNED_OFF}"));
    assert!(lines(&dashboards).is_empty());
    let in_chats = IN_CHATS
        .replace("antialiased;", &format!("antialiased; {TURNED_OFF}"))
        .replace("pointer;", &format!("pointer; {TURNED_OFF}"));
    assert!(lines(&in_chats).is_empty());
}

#[test]
fn a_font_written_after_it_turns_them_on_again() {
    let page = |inside: &str| format!("body {{ {inside} }}");
    assert_eq!(lines(&page(&format!("{TURNED_OFF} font: 1rem system-ui"))), [1, 1]);
    assert!(lines(&page(&format!("font: 1rem system-ui; {TURNED_OFF}"))).is_empty());
    assert!(
        lines(&page("font: 1rem system-ui; FONT-VARIANT: small-caps No-Contextual !important")).is_empty()
    );
    assert_eq!(lines(&page("font: 1rem system-ui; font-variant-ligatures: contextual")), [1, 1]);
}

#[test]
fn only_a_rule_that_always_holds_for_the_whole_page_turns_them_off_for_it() {
    for around in ["@media print", "@supports (color: red)", "main"] {
        let sheet = format!("{around} {{ body {{ font-family: system-ui; {TURNED_OFF} }} }}");
        assert_eq!(lines(&sheet), [1], "{around}");
    }
    assert_eq!(lines(&format!("p {{ font-family: system-ui; {TURNED_OFF} }}")), [1]);
    assert!(lines(&format!("html, p {{ font-family: system-ui; {TURNED_OFF} }}")).is_empty());
}

#[test]
fn says_nothing_of_a_sheet_that_takes_no_system_font() {
    assert!(lines("/* not system-ui */ body { font: 1rem Georgia, serif }").is_empty());
}
