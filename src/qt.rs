use std::fs;
use std::path::Path;

pub(crate) fn contains_qt_macro(path: &Path) -> bool {
  let Ok(content) = fs::read_to_string(path) else {
    return false;
  };
  content.lines().any(|line| {
    let trimmed = line.trim();
    !trimmed.starts_with("//")
      && (trimmed.contains("Q_OBJECT") || trimmed.contains("Q_GADGET") || trimmed.contains("Q_NAMESPACE"))
  })
}

fn looks_like_char_literal(chars: &std::iter::Peekable<std::str::Chars<'_>>) -> bool {
  let mut lookahead = chars.clone();
  match lookahead.next() {
    None | Some('\n') | Some('\r') => return false,
    Some('\\') => {
      if lookahead.next().is_none() {
        return false;
      }
    }
    Some(_) => {}
  }
  matches!(lookahead.next(), Some('\''))
}

fn scan_cpp_source(content: &str) -> (String, String) {
  let mut include_code = String::with_capacity(content.len());
  let mut macro_code = String::with_capacity(content.len());
  let mut chars = content.chars().peekable();
  while let Some(ch) = chars.next() {
    if ch == '/' {
      match chars.peek().copied() {
        Some('/') => {
          chars.next();
          for c in chars.by_ref() {
            if c == '\n' {
              include_code.push('\n');
              macro_code.push('\n');
              break;
            }
          }
        }
        Some('*') => {
          chars.next();
          let mut prev = None;
          for c in chars.by_ref() {
            if prev == Some('*') && c == '/' {
              break;
            }
            if c == '\n' {
              include_code.push('\n');
              macro_code.push('\n');
            } else {
              include_code.push(' ');
              macro_code.push(' ');
            }
            prev = Some(c);
          }
        }
        _ => {
          include_code.push(ch);
          macro_code.push(ch);
        }
      }
    } else if ch == '"' {
      include_code.push(ch);
      macro_code.push(' ');
      let mut escaped = false;
      for c in chars.by_ref() {
        include_code.push(c);
        if c == '\n' {
          macro_code.push('\n');
        } else {
          macro_code.push(' ');
        }
        if escaped {
          escaped = false;
        } else if c == '\\' {
          escaped = true;
        } else if c == '"' {
          break;
        }
      }
    } else if ch == '\'' && looks_like_char_literal(&chars) {
      include_code.push(ch);
      macro_code.push(' ');
      let mut escaped = false;
      for c in chars.by_ref() {
        include_code.push(c);
        if c == '\n' {
          macro_code.push('\n');
        } else {
          macro_code.push(' ');
        }
        if escaped {
          escaped = false;
        } else if c == '\\' {
          escaped = true;
        } else if c == '\'' {
          break;
        }
      }
    } else {
      include_code.push(ch);
      macro_code.push(ch);
    }
  }
  (include_code, macro_code)
}

fn is_qt_macro_ident(ident: &str) -> bool {
  matches!(ident, "Q_OBJECT" | "Q_GADGET" | "Q_NAMESPACE")
}

fn has_qt_macro_in_code(code: &str) -> bool {
  let mut ident = String::new();
  for ch in code.chars() {
    if ch.is_alphanumeric() || ch == '_' {
      ident.push(ch);
    } else if !ident.is_empty() {
      if is_qt_macro_ident(&ident) {
        return true;
      }
      ident.clear();
    }
  }
  is_qt_macro_ident(&ident)
}

fn find_inline_moc_include(code: &str, stem: &str) -> Option<String> {
  let expected = format!("{stem}.moc");
  for line in code.lines() {
    let line = line.trim_start();
    let Some(rest) = line.strip_prefix('#') else {
      continue;
    };
    let rest = rest.trim_start();
    let Some(after_include) = rest.strip_prefix("include") else {
      continue;
    };
    if after_include.chars().next().is_some_and(|ch| ch.is_alphanumeric() || ch == '_') {
      continue;
    }
    let rest = after_include.trim_start();
    let Some(after_quote) = rest.strip_prefix('"') else {
      continue;
    };
    let Some(end) = after_quote.find('"') else {
      continue;
    };
    if expected.as_str() == &after_quote[..end] {
      return Some(expected);
    }
  }
  None
}

pub(crate) fn detect_inline_moc(path: &Path) -> Option<String> {
  let content = fs::read_to_string(path).ok()?;
  let stem = path.file_stem().and_then(|s| s.to_str())?;
  let (include_code, macro_code) = scan_cpp_source(&content);
  let included = find_inline_moc_include(&include_code, stem)?;
  if has_qt_macro_in_code(&macro_code) { Some(included) } else { None }
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::path::{Path, PathBuf};

  use super::*;
  use crate::scanner::scan_project_files;

  struct TempDir(PathBuf);

  impl TempDir {
    fn new(tag: &str) -> Self {
      let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before epoch")
        .as_nanos();
      let pid = std::process::id();
      let path = std::env::temp_dir().join(format!("jekt-test-{tag}-{pid}-{nanos}"));
      fs::create_dir_all(&path).expect("create temp dir");
      Self(path)
    }

    fn path(&self) -> &Path {
      &self.0
    }
  }

  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn write_file(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
      fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, contents).expect("write temp file");
  }

  #[test]
  fn inline_moc_detection_skips_comments_strings_and_word_fragments() {
    let tmp = TempDir::new("inline-moc-detect");
    let source = tmp.path().join("foo.cc");
    write_file(
      &source,
      "// Q_OBJECT\n/* Q_OBJECT */\nconst char* s = \"Q_OBJECT\";\n#include \"foo.moc\"\n",
    );
    assert_eq!(detect_inline_moc(&source), None);

    write_file(&source, "class X { MY_Q_OBJECT Q_OBJECT_FAKE };\n#include \"foo.moc\"\n");
    assert_eq!(detect_inline_moc(&source), None);

    write_file(&source, "class X { Q_OBJECT };\n  #   include   \"foo.moc\"\n");
    assert_eq!(detect_inline_moc(&source), Some("foo.moc".to_string()));

    write_file(&source, "class X { Q_GADGET };\n#include \"foo.moc\"\n");
    assert_eq!(detect_inline_moc(&source), Some("foo.moc".to_string()));

    write_file(&source, "namespace N { Q_NAMESPACE }\n#include \"foo.moc\"\n");
    assert_eq!(detect_inline_moc(&source), Some("foo.moc".to_string()));

    write_file(&source, "class X { Q_OBJECT };\n#include \"bar.moc\"\n");
    assert_eq!(detect_inline_moc(&source), None);

    write_file(&source, "class X { Q_OBJECT };\n#include \"moc_foo.cpp\"\n");
    assert_eq!(detect_inline_moc(&source), None);
  }

  #[test]
  fn scan_project_files_sorts_inline_moc_sources_and_ignores_headers_and_c_files() {
    let tmp = TempDir::new("inline-moc-scan");
    let root = tmp.path();
    write_file(
      &root.join("include/foo.hpp"),
      "#pragma once\nclass H { Q_OBJECT };\n#include \"foo.moc\"\n",
    );
    write_file(
      &root.join("src/z/widget.cc"),
      "class Z { Q_OBJECT };\n#include \"widget.moc\"\n",
    );
    write_file(
      &root.join("src/a/widget.cc"),
      "class A { Q_OBJECT };\n#include \"widget.moc\"\n",
    );
    write_file(
      &root.join("src/bin/tool.cc"),
      "class T { Q_OBJECT };\n#include \"tool.moc\"\n",
    );
    write_file(&root.join("src/ignore.c"), "Q_OBJECT\n#include \"ignore.moc\"\n");

    let files = scan_project_files(root, &[]);
    assert!(files.moc_headers.contains(&root.join("include/foo.hpp")));
    assert_eq!(
      files.moc_inline,
      vec![
        (root.join("src/a/widget.cc"), "widget.moc".to_string()),
        (root.join("src/bin/tool.cc"), "tool.moc".to_string()),
        (root.join("src/z/widget.cc"), "widget.moc".to_string()),
      ]
    );
  }
}
