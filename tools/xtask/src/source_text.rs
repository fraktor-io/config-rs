// SPDX-License-Identifier: Apache-2.0

//! Rust and Lean source with its comments and strings blanked, so that a word in prose never counts as code.

/// Blanks `text[from..to]`, but keeps its line breaks, so that line numbers stay right.
fn blank(out: &mut String, text: &[char]) {
  out.extend(text.iter().map(|&c| if c == '\n' { '\n' } else { ' ' }));
}

fn starts_with(text: &[char], at: usize, token: &str) -> bool {
  token.chars().enumerate().all(|(offset, c)| text.get(at + offset) == Some(&c))
}

/// The end of the nested block comment that opens at `at`.
fn block_comment_end(text: &[char], at: usize, open: &str, close: &str) -> usize {
  let mut depth = 0_usize;
  let mut i = at;
  while i < text.len() {
    if starts_with(text, i, open) {
      depth += 1;
      i += open.len();
    } else if starts_with(text, i, close) {
      depth -= 1;
      i += close.len();
      if depth == 0 {
        return i;
      }
    } else {
      i += 1;
    }
  }
  i
}

fn line_end(text: &[char], at: usize) -> usize {
  text[at..].iter().position(|&c| c == '\n').map_or(text.len(), |offset| at + offset)
}

/// The end of the string whose opening quote is at `at`.
fn string_end(text: &[char], at: usize) -> usize {
  let mut i = at + 1;
  while i < text.len() {
    match text[i] {
      | '\\' => i += 2,
      | '"' => return i + 1,
      | _ => i += 1,
    }
  }
  text.len()
}

/// The end of the raw string at `at`, if one starts there: `r"..."`, `r#"..."#`, and so on.
fn raw_string_end(text: &[char], at: usize) -> Option<usize> {
  if text[at] != 'r' {
    return None;
  }
  let hashes = text[at + 1..].iter().take_while(|&&c| c == '#').count();
  let open = at + 1 + hashes;
  if text.get(open) != Some(&'"') {
    return None;
  }
  let close: String = std::iter::once('"').chain(std::iter::repeat_n('#', hashes)).collect();
  let end = (open + 1..text.len()).find(|&i| starts_with(text, i, &close));
  Some(end.map_or(text.len(), |i| i + close.len()))
}

/// The end of the character literal at `at`. A lifetime such as `'a` is not one.
fn char_literal_end(text: &[char], at: usize) -> Option<usize> {
  if text.get(at + 1) == Some(&'\\') {
    let close = text[at + 3..].iter().position(|&c| c == '\'')?;
    return Some(at + 3 + close + 1);
  }
  (text.get(at + 2) == Some(&'\'')).then_some(at + 3)
}

fn is_word(c: char) -> bool {
  c.is_alphanumeric() || c == '_'
}

fn code(source: &str, token_end: impl Fn(&[char], usize) -> Option<usize>) -> String {
  let text: Vec<char> = source.chars().collect();
  let mut out = String::with_capacity(source.len());
  let mut i = 0;
  while i < text.len() {
    match token_end(&text, i) {
      | Some(end) => {
        let end = end.min(text.len());
        blank(&mut out, &text[i..end]);
        i = end;
      },
      | None => {
        out.push(text[i]);
        i += 1;
      },
    }
  }
  out
}

/// The code of a Rust file, without comments, string literals, and character literals.
pub fn rust_code(source: &str) -> String {
  code(source, |text, at| {
    let after_word = at > 0 && is_word(text[at - 1]);
    if starts_with(text, at, "//") {
      Some(line_end(text, at))
    } else if starts_with(text, at, "/*") {
      Some(block_comment_end(text, at, "/*", "*/"))
    } else if text[at] == '"' {
      Some(string_end(text, at))
    } else if text[at] == '\'' {
      char_literal_end(text, at)
    } else if !after_word || matches!(text[at - 1], 'b' | 'c') {
      raw_string_end(text, at)
    } else {
      None
    }
  })
}

/// The code of a Lean file, without comments and string literals.
pub fn lean_code(source: &str) -> String {
  code(source, |text, at| {
    if starts_with(text, at, "/-") {
      Some(block_comment_end(text, at, "/-", "-/"))
    } else if starts_with(text, at, "--") {
      Some(line_end(text, at))
    } else if text[at] == '"' {
      Some(string_end(text, at))
    } else if text[at] == '\'' && !(at > 0 && (is_word(text[at - 1]) || text[at - 1] == '\'')) {
      // After a letter, the quote belongs to a name such as `h'`.
      char_literal_end(text, at)
    } else {
      None
    }
  })
}

/// The 1-based lines of `code` where `word` stands alone, that is, not inside a longer identifier.
pub fn lines_with_word(code: &str, word: &str) -> Vec<usize> {
  let mut lines = Vec::new();
  for (index, line) in code.lines().enumerate() {
    let alone = line.match_indices(word).any(|(at, _)| {
      let before = line[..at].chars().next_back();
      let after = line[at + word.len()..].chars().next();
      !before.is_some_and(is_word) && !after.is_some_and(is_word)
    });
    if alone {
      lines.push(index + 1);
    }
  }
  lines
}

/// Blanks every item under `#[cfg(test)]`. `code` must already be free of comments and strings.
pub fn without_test_items(code: &str) -> String {
  const ATTRIBUTE: &str = "#[cfg(test)]";
  let mut out = String::with_capacity(code.len());
  let mut rest = code;
  while let Some(at) = rest.find(ATTRIBUTE) {
    out.push_str(&rest[..at]);
    let end = at + item_end(&rest[at..]);
    out.extend(rest[at..end].chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
    rest = &rest[end..];
  }
  out.push_str(rest);
  out
}

/// The end of the item at the start of `code`: its closing brace, or a semicolon outside of all brackets.
fn item_end(code: &str) -> usize {
  let mut depth = 0_usize;
  for (at, c) in code.char_indices() {
    match c {
      | '{' | '[' | '(' => depth += 1,
      | '}' | ']' | ')' => {
        depth = depth.saturating_sub(1);
        if depth == 0 && c == '}' {
          return at + 1;
        }
      },
      | ';' if depth == 0 => return at + 1,
      | _ => {},
    }
  }
  code.len()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn rust_prose_and_literals_are_not_code() {
    let source = "//! std::fs\n/* a /* std::io */ std::io */\nlet a = \"std::env \\\" std::fs\";\nlet b = r#\"std::x \" y\"#;\nfn f<'a>(c: &'a str) { let q = '\"'; let e = '\\''; std::mem::swap(); }\n";
    assert_eq!(lines_with_word(&rust_code(source), "std"), [5]);
    assert_eq!(rust_code(source).lines().count(), source.lines().count());
  }

  #[test]
  fn an_identifier_that_ends_in_r_does_not_open_a_raw_string() {
    assert_eq!(rust_code("var\"x\" y"), "var    y");
    assert_eq!(rust_code("br\"\\\" std"), "b     std");
  }

  #[test]
  fn a_longer_identifier_does_not_match() {
    assert!(lines_with_word("adaptor_std::x; stdx; no_std", "std").is_empty());
    assert_eq!(lines_with_word("use ::std::fs;", "std"), [1]);
  }

  #[test]
  fn test_items_are_removed_and_later_code_stays() {
    let code =
      "#[cfg(test)]\n#[path = \"x\"]\nmod tests;\nuse a;\n#[cfg(test)]\nmod t { fn f() { std::x(); } }\nstd::y();\n";
    assert_eq!(lines_with_word(&without_test_items(code), "std"), [7]);
  }

  #[test]
  fn a_lean_quote_literal_does_not_open_a_string() {
    for literal in ["'\"'", "'\\\"'"] {
      let code = lean_code(&format!("def q := {literal}\ntheorem h' : True := by sorry -- h''\n"));
      assert_eq!(lines_with_word(&code, "sorry"), [2], "{literal}");
    }
  }

  #[test]
  fn lean_comments_are_not_code() {
    let source =
      "/-- no sorry /- axiom -/ here -/\ntheorem a : 1 = 1 := by -- sorry\n  rfl\n#print axioms a\n  sorry\n";
    let code = lean_code(source);
    assert_eq!(lines_with_word(&code, "sorry"), [5]);
    assert!(lines_with_word(&code, "axiom").is_empty());
  }
}
