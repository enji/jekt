use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn contains_qt_macro(path: &Path) -> bool {
  let Ok(content) = fs::read_to_string(path) else {
    return false;
  };
  let (_include_code, macro_code) = scan_cpp_source(&content);
  has_qt_macro_in_code(&macro_code)
}

fn is_identifier_char(ch: char) -> bool {
  ch.is_ascii_alphanumeric() || ch == '_'
}

fn raw_prefix_tail(ch: char, chars: &std::iter::Peekable<std::str::Chars<'_>>) -> Option<&'static str> {
  let mut probe = chars.clone();
  match ch {
    'R' => (probe.next() == Some('"')).then_some("\""),
    'u' => {
      let mut u8_probe = chars.clone();
      if u8_probe.next() == Some('8') && u8_probe.next() == Some('R') && u8_probe.next() == Some('"') {
        Some("8R\"")
      } else if probe.next() == Some('R') && probe.next() == Some('"') {
        Some("R\"")
      } else {
        None
      }
    }
    'U' | 'L' => (probe.next() == Some('R') && probe.next() == Some('"')).then_some("R\""),
    _ => None,
  }
}

fn push_blank(include_code: &mut String, macro_code: &mut String, ch: char) {
  if ch == '\n' {
    include_code.push('\n');
    macro_code.push('\n');
  } else {
    include_code.push(' ');
    macro_code.push(' ');
  }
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
  let mut prev_char: Option<char> = None;
  while let Some(ch) = chars.next() {
    if !prev_char.is_some_and(is_identifier_char)
      && let Some(tail) = raw_prefix_tail(ch, &chars)
    {
      let mut probe = chars.clone();
      for _ in tail.chars() {
        probe.next();
      }
      let mut delimiter = String::new();
      let mut found_open = false;
      for c in probe {
        if c == '(' {
          found_open = true;
          break;
        }
        if delimiter.chars().count() >= 16 || c.is_whitespace() || c == '\\' || c == ')' {
          break;
        }
        delimiter.push(c);
      }
      if found_open {
        push_blank(&mut include_code, &mut macro_code, ch);
        for c in tail.chars() {
          push_blank(&mut include_code, &mut macro_code, c);
        }
        for c in delimiter.chars() {
          push_blank(&mut include_code, &mut macro_code, c);
        }
        push_blank(&mut include_code, &mut macro_code, '(');
        for _ in tail.chars() {
          chars.next();
        }
        for _ in delimiter.chars() {
          chars.next();
        }
        chars.next();

        let closing: Vec<char> = format!("){delimiter}\"").chars().collect();
        let mut window: Vec<char> = Vec::new();
        let mut last = '(';
        for c in chars.by_ref() {
          last = c;
          push_blank(&mut include_code, &mut macro_code, c);
          window.push(c);
          if window.len() > closing.len() {
            window.remove(0);
          }
          if window.len() == closing.len() && window == closing {
            break;
          }
        }
        prev_char = Some(last);
        continue;
      }
    }
    if ch == '/' {
      match chars.peek().copied() {
        Some('/') => {
          chars.next();
          let mut last = '/';
          for c in chars.by_ref() {
            last = c;
            if c == '\n' {
              include_code.push('\n');
              macro_code.push('\n');
              break;
            }
          }
          prev_char = Some(last);
        }
        Some('*') => {
          chars.next();
          let mut prev = None;
          let mut last = '/';
          for c in chars.by_ref() {
            last = c;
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
          prev_char = Some(last);
        }
        _ => {
          include_code.push(ch);
          macro_code.push(ch);
          prev_char = Some(ch);
        }
      }
    } else if ch == '"' {
      include_code.push(ch);
      macro_code.push(' ');
      let mut escaped = false;
      let mut last = ch;
      for c in chars.by_ref() {
        last = c;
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
      prev_char = Some(last);
    } else if ch == '\'' && looks_like_char_literal(&chars) {
      include_code.push(ch);
      macro_code.push(' ');
      let mut escaped = false;
      let mut last = ch;
      for c in chars.by_ref() {
        last = c;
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
      prev_char = Some(last);
    } else {
      include_code.push(ch);
      macro_code.push(ch);
      prev_char = Some(ch);
    }
  }
  (include_code, macro_code)
}

fn is_qt_macro_ident(ident: &str) -> bool {
  matches!(ident, "Q_OBJECT" | "Q_GADGET" | "Q_NAMESPACE" | "Q_NAMESPACE_EXPORT")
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

fn parse_quoted_include(line: &str) -> Option<&str> {
  let line = line.trim_start();
  let rest = line.strip_prefix('#')?.trim_start();
  let after_include = rest.strip_prefix("include")?;
  if after_include.chars().next().is_some_and(|ch| ch.is_alphanumeric() || ch == '_') {
    return None;
  }
  let rest = after_include.trim_start();
  let after_quote = rest.strip_prefix('"')?;
  let end = after_quote.find('"')?;
  Some(&after_quote[..end])
}

fn find_inline_moc_include(code: &str, stem: &str) -> Option<String> {
  let expected = format!("{stem}.moc");
  for line in code.lines() {
    if let Some(included) = parse_quoted_include(line)
      && included == expected
    {
      return Some(expected);
    }
  }
  None
}

fn normalize_header_moc_include(raw: &str) -> Option<String> {
  let normalized = raw.replace('\\', "/");
  if normalized.is_empty() {
    return None;
  }
  let mut parts = Vec::new();
  for segment in normalized.split('/') {
    match segment {
      "" => return None,
      "." => {}
      ".." => {
        parts.pop()?;
      }
      part => parts.push(part),
    }
  }
  if parts.is_empty() { None } else { Some(parts.join("/")) }
}

fn header_moc_stem(include: &str) -> Option<&str> {
  let file = include.rsplit('/').next()?;
  let stem = file.strip_prefix("moc_")?.strip_suffix(".cpp")?;
  if stem.is_empty() { None } else { Some(stem) }
}

pub(crate) fn detect_header_moc_includes(path: &Path) -> Vec<String> {
  let Ok(content) = fs::read_to_string(path) else {
    return Vec::new();
  };
  let (include_code, _macro_code) = scan_cpp_source(&content);
  let mut includes = BTreeSet::new();
  for line in include_code.lines() {
    let Some(raw_include) = parse_quoted_include(line) else {
      continue;
    };
    let Some(include) = normalize_header_moc_include(raw_include) else {
      continue;
    };
    if header_moc_stem(&include).is_some() {
      includes.insert(include);
    }
  }
  includes.into_iter().collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeaderMocAssignment {
  pub(crate) source: PathBuf,
  pub(crate) header: PathBuf,
  pub(crate) include: String,
}

#[derive(Debug, Default)]
pub(crate) struct HeaderMocPlan {
  pub(crate) suppressed_headers: BTreeSet<PathBuf>,
  pub(crate) assignments: Vec<HeaderMocAssignment>,
  pub(crate) warnings: Vec<String>,
}

struct HeaderRecord {
  abs: PathBuf,
  rel: String,
  no_ext: String,
  stem: String,
}

fn project_relative(path: &Path, project_dir: &Path) -> Option<String> {
  let rel = path.strip_prefix(project_dir).ok()?;
  let raw = rel.to_string_lossy().replace('\\', "/");
  normalize_header_moc_include(&raw)
}

fn join_relative(parts: &[&str]) -> String {
  parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join("/")
}

fn strip_relative_extension(rel: &str) -> String {
  Path::new(rel).with_extension("").to_string_lossy().replace('\\', "/")
}

fn header_file_exists(project_dir: &Path, candidate: &str) -> Option<String> {
  for ext in crate::scanner::HDR_EXTS {
    let rel = format!("{candidate}.{ext}");
    if project_dir.join(&rel).is_file() {
      return Some(rel);
    }
  }
  None
}

fn find_non_qt_header(project_dir: &Path, header_stem: &str, includer_dir: &str, include_dir: &str) -> Option<String> {
  if !include_dir.is_empty() {
    let mut candidates = Vec::new();
    for base in [includer_dir, "src", "include", ""] {
      let candidate = join_relative(&[base, include_dir, header_stem]);
      if (candidate.starts_with("src/") || candidate.starts_with("include/")) && !candidates.contains(&candidate) {
        candidates.push(candidate);
      }
    }
    candidates.sort();
    for candidate in candidates {
      if let Some(found) = header_file_exists(project_dir, &candidate) {
        return Some(found);
      }
    }
    return None;
  }

  let mut candidates = Vec::new();
  for base in [includer_dir, "src", "include"] {
    let candidate = join_relative(&[base, header_stem]);
    if (candidate.starts_with("src/") || candidate.starts_with("include/")) && !candidates.contains(&candidate) {
      candidates.push(candidate);
    }
  }
  candidates.sort();
  for candidate in candidates {
    if let Some(found) = header_file_exists(project_dir, &candidate) {
      return Some(found);
    }
  }
  let mut found = Vec::new();
  for root_name in ["src", "include"] {
    let root = project_dir.join(root_name);
    if !root.is_dir() {
      continue;
    }
    for entry in walkdir::WalkDir::new(&root).into_iter().filter_map(Result::ok) {
      let path = entry.path();
      if path.is_file()
        && crate::scanner::has_ext(path, crate::scanner::HDR_EXTS)
        && path.file_stem().and_then(|stem| stem.to_str()) == Some(header_stem)
        && let Ok(rel) = path.strip_prefix(project_dir)
      {
        found.push(rel.to_string_lossy().replace('\\', "/"));
      }
    }
  }
  found.sort();
  found.dedup();
  found.into_iter().next()
}

pub(crate) fn plan_header_moc_inlines(
  project_dir: &Path,
  moc_headers: &[PathBuf],
  moc_header_includes: &[(PathBuf, Vec<String>)],
  bin_entry_set: &HashSet<PathBuf>,
  example_sources: &[PathBuf],
  test_sources: &[PathBuf],
) -> Result<HeaderMocPlan, String> {
  let canonical = |path: &Path| {
    let candidate = if path.is_absolute() { path.to_path_buf() } else { project_dir.join(path) };
    fs::canonicalize(&candidate).unwrap_or(candidate)
  };
  let bin_entries: HashSet<PathBuf> = bin_entry_set.iter().map(|path| canonical(path)).collect();
  let example_set: HashSet<PathBuf> = example_sources.iter().map(|path| canonical(path)).collect();
  let test_set: HashSet<PathBuf> = test_sources.iter().map(|path| canonical(path)).collect();

  let mut seen_headers = BTreeSet::new();
  let mut headers = Vec::new();
  for header in moc_headers {
    if !seen_headers.insert(header.clone()) {
      continue;
    }
    let Some(rel) = project_relative(header, project_dir) else {
      continue;
    };
    let Some(stem) = Path::new(&rel).file_stem().and_then(|stem| stem.to_str()).map(str::to_string) else {
      continue;
    };
    headers.push(HeaderRecord {
      abs: header.clone(),
      no_ext: strip_relative_extension(&rel),
      rel,
      stem,
    });
  }
  headers.sort_by(|left, right| left.rel.cmp(&right.rel).then_with(|| left.abs.cmp(&right.abs)));

  let mut sources: Vec<&(PathBuf, Vec<String>)> = moc_header_includes.iter().collect();
  sources.sort_by(|left, right| left.0.cmp(&right.0));
  let mut seen_sources = BTreeSet::new();
  let mut suppressed_headers = BTreeSet::new();
  let mut assignments = Vec::new();
  let mut warnings = BTreeSet::new();
  let mut owners: BTreeMap<PathBuf, (PathBuf, String)> = BTreeMap::new();
  let mut assigned = BTreeSet::new();

  for (source, raw_includes) in sources {
    if !seen_sources.insert(source.clone()) {
      continue;
    }
    let Some(source_rel) = project_relative(source, project_dir) else {
      continue;
    };
    let includer_dir = source_rel.rsplit_once('/').map(|(dir, _)| dir.to_string()).unwrap_or_default();
    let source_key = canonical(source);
    let source_is_disallowed =
      bin_entries.contains(&source_key) || example_set.contains(&source_key) || test_set.contains(&source_key);

    let mut includes = raw_includes.clone();
    includes.sort();
    includes.dedup();
    for raw_include in includes {
      let Some(include) = normalize_header_moc_include(&raw_include) else {
        continue;
      };
      let Some(header_stem) = header_moc_stem(&include) else {
        continue;
      };
      let include_dir = include.rsplit_once('/').map(|(dir, _)| dir.to_string()).unwrap_or_default();

      let mut candidates = Vec::new();
      if !include_dir.is_empty() {
        for base in [includer_dir.as_str(), "src", "include", ""] {
          let candidate = join_relative(&[base, &include_dir, header_stem]);
          if !candidates.contains(&candidate) {
            candidates.push(candidate);
          }
        }
        candidates.sort();
      }

      let mut matched: Vec<&HeaderRecord> = Vec::new();
      if include_dir.is_empty() {
        let same_dir = join_relative(&[&includer_dir, header_stem]);
        for header in &headers {
          if header.no_ext == same_dir {
            matched.push(header);
          }
        }
        if matched.is_empty() {
          for header in &headers {
            if header.stem == header_stem {
              matched.push(header);
            }
          }
        }
      } else {
        for header in &headers {
          if candidates.iter().any(|candidate| candidate == &header.no_ext) {
            matched.push(header);
          }
        }
      }
      matched.sort_by(|left, right| left.rel.cmp(&right.rel).then_with(|| left.abs.cmp(&right.abs)));
      matched.dedup_by(|left, right| left.abs == right.abs);

      if matched.is_empty() {
        if let Some(found) = find_non_qt_header(project_dir, header_stem, &includer_dir, &include_dir) {
          warnings.insert(format!(
            "warning: {source_rel} includes \"{include}\" but no Qt MOC header matched \"{header_stem}\"; found non-Qt header {found}; leaving it to the compiler"
          ));
        }
        continue;
      }
      if matched.len() > 1 {
        let names: Vec<&str> = matched.iter().map(|header| header.rel.as_str()).collect();
        return Err(format!(
          "Ambiguous header MOC include \"{include}\" from {source_rel}; candidates: {}",
          names.join(", ")
        ));
      }
      let header = matched[0];
      if source_is_disallowed {
        return Err(format!(
          "Cannot include \"{include}\" from {source_rel}: inlining a project header's moc_*.cpp is supported only from shared src/ implementation files, not binary entries, examples, or tests (header: {})",
          header.rel
        ));
      }
      if let Some((owner_source, owner_rel)) = owners.get(&header.abs) {
        if owner_source != &source_key {
          return Err(format!(
            "Duplicate header MOC include for header {}: {owner_rel} and {source_rel} both resolve \"{include}\"",
            header.rel
          ));
        }
      } else {
        owners.insert(header.abs.clone(), (source_key.clone(), source_rel.clone()));
      }
      let key = (source.clone(), header.abs.clone(), include.clone());
      if assigned.insert(key) {
        suppressed_headers.insert(header.abs.clone());
        assignments.push(HeaderMocAssignment {
          source: source.clone(),
          header: header.abs.clone(),
          include,
        });
      }
    }
  }

  assignments.sort_by(|left, right| {
    left
      .source
      .cmp(&right.source)
      .then_with(|| left.include.cmp(&right.include))
      .then_with(|| left.header.cmp(&right.header))
  });
  Ok(HeaderMocPlan {
    suppressed_headers,
    assignments,
    warnings: warnings.into_iter().collect(),
  })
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

  #[test]
  fn raw_strings_and_exact_qt_macros_are_lexer_aware() {
    let raw = "R\"(Q_OBJECT #include \"moc_foo.cpp\")\"\n\nR\"tag(Q_OBJECT)\"tag\n";
    let (include_code, macro_code) = scan_cpp_source(raw);
    assert!(!include_code.contains("moc_foo.cpp"), "{include_code}");
    assert!(!macro_code.contains("Q_OBJECT"), "{macro_code}");

    let (_, macro_code) = scan_cpp_source("u8R\"(Q_OBJECT)\"\n");
    assert!(!macro_code.contains("Q_OBJECT"), "{macro_code}");
    let (include_code, _) = scan_cpp_source("FOOR\"(Q_OBJECT)\"\n");
    assert!(include_code.contains("Q_OBJECT"), "{include_code}");

    let (include_code, macro_code) = scan_cpp_source("R\"(unterminated\nQ_OBJECT\n");
    assert!(!include_code.contains("Q_OBJECT"), "{include_code}");
    assert!(!macro_code.contains("Q_OBJECT"), "{macro_code}");

    let tmp = TempDir::new("qt-macros");
    let source = tmp.path().join("sample.h");
    for content in [
      "class X { Q_OBJECT };",
      "class X { Q_GADGET };",
      "Q_NAMESPACE",
      "Q_NAMESPACE_EXPORT",
    ] {
      write_file(&source, content);
      assert!(contains_qt_macro(&source), "expected macro in {content}");
    }
    for content in [
      "MY_Q_OBJECT",
      "Q_OBJECT_FAKE",
      "Q_NAMESPACE_FOO",
      "/* Q_OBJECT */",
      "int x; // Q_OBJECT",
      "const char* s = \"Q_OBJECT\";",
      "R\"(Q_OBJECT)\"",
    ] {
      write_file(&source, content);
      assert!(!contains_qt_macro(&source), "unexpected macro in {content}");
    }
  }

  #[test]
  fn detect_header_moc_includes_normalizes_and_rejects_invalid_paths() {
    let tmp = TempDir::new("header-includes");
    let source = tmp.path().join("src/sample.cpp");
    write_file(
      &source,
      r#"  #  include   "sub\moc_bar.cpp"
#include "moc_foo.cpp"
#include <moc_ignored.cpp>
#include "moc_.cpp"
#include "my_moc_foo.cpp"
#include "moc_foo.cc"
#include "../moc_escape.cpp"
#include "a//moc_empty.cpp"
#include "moc_foo.cpp"
"#,
    );
    assert_eq!(
      detect_header_moc_includes(&source),
      vec!["moc_foo.cpp".to_string(), "sub/moc_bar.cpp".to_string()]
    );
  }

  #[test]
  fn plan_header_moc_inlines_resolves_same_dir_path_qualified_and_warns() {
    let tmp = TempDir::new("header-plan-ok");
    let root = tmp.path();
    // .hpp avoids colliding with .H on case-insensitive filesystems.
    write_file(&root.join("src/plain.hpp"), "class Plain {};\n");
    let headers = vec![
      root.join("src/a/widget.h"),
      root.join("src/b/widget.h"),
      root.join("include/sub/thing.h"),
    ];
    let sources = vec![
      (root.join("src/a/main.cpp"), vec!["moc_widget.cpp".to_string()]),
      (root.join("src/other.cpp"), vec!["sub/moc_thing.cpp".to_string()]),
      (root.join("src/plain.cpp"), vec!["moc_plain.cpp".to_string()]),
      (root.join("src/missing.cpp"), vec!["moc_missing.cpp".to_string()]),
    ];
    let plan = plan_header_moc_inlines(root, &headers, &sources, &std::collections::HashSet::new(), &[], &[]).expect("plan");
    assert!(plan.suppressed_headers.contains(&root.join("src/a/widget.h")));
    assert!(plan.suppressed_headers.contains(&root.join("include/sub/thing.h")));
    assert_eq!(plan.assignments.len(), 2);
    assert!(plan.assignments.iter().any(|assignment| {
      assignment.source == root.join("src/a/main.cpp")
        && assignment.header == root.join("src/a/widget.h")
        && assignment.include == "moc_widget.cpp"
    }));
    assert!(plan.assignments.iter().any(|assignment| {
      assignment.source == root.join("src/other.cpp")
        && assignment.header == root.join("include/sub/thing.h")
        && assignment.include == "sub/moc_thing.cpp"
    }));
    assert!(
      plan.warnings.iter().any(|warning| warning.contains("src/plain.hpp")
        && warning.contains("moc_plain.cpp")
        && warning.contains("src/plain.cpp")),
      "warnings: {:?}",
      plan.warnings
    );
    assert!(!plan.warnings.iter().any(|warning| warning.contains("moc_missing.cpp")));
  }

  #[test]
  fn plan_header_moc_inlines_reports_ambiguity_duplicates_and_ownership() {
    let tmp = TempDir::new("header-plan-errors");
    let root = tmp.path();
    let headers = vec![root.join("src/a/widget.h"), root.join("src/b/widget.h")];
    let sources = vec![(root.join("src/other.cpp"), vec!["moc_widget.cpp".to_string()])];
    let error = plan_header_moc_inlines(root, &headers, &sources, &std::collections::HashSet::new(), &[], &[])
      .expect_err("ambiguous two dirs");
    assert!(error.contains("Ambiguous header MOC include"), "{error}");
    assert!(
      error.contains("src/a/widget.h") && error.contains("src/b/widget.h"),
      "{error}"
    );

    let headers = vec![root.join("src/widget.h"), root.join("src/widget.hpp")];
    let sources = vec![(root.join("src/widget.cpp"), vec!["moc_widget.cpp".to_string()])];
    let error = plan_header_moc_inlines(root, &headers, &sources, &std::collections::HashSet::new(), &[], &[])
      .expect_err("ambiguous h/hpp");
    assert!(error.contains("Ambiguous header MOC include"), "{error}");

    let headers = vec![root.join("src/widget.h")];
    let sources = vec![
      (root.join("src/a.cpp"), vec!["moc_widget.cpp".to_string()]),
      (root.join("src/b.cpp"), vec!["moc_widget.cpp".to_string()]),
    ];
    let error =
      plan_header_moc_inlines(root, &headers, &sources, &std::collections::HashSet::new(), &[], &[]).expect_err("duplicate");
    assert!(error.contains("Duplicate header MOC include"), "{error}");
    assert!(error.contains("src/a.cpp") && error.contains("src/b.cpp"), "{error}");

    for (source, bin_entries, examples, tests) in [
      (
        root.join("src/bin/tool.cpp"),
        std::collections::HashSet::from([root.join("src/bin/tool.cpp")]),
        vec![],
        vec![],
      ),
      (
        root.join("examples/demo.cpp"),
        std::collections::HashSet::new(),
        vec![root.join("examples/demo.cpp")],
        vec![],
      ),
      (
        root.join("tests/demo.cpp"),
        std::collections::HashSet::new(),
        vec![],
        vec![root.join("tests/demo.cpp")],
      ),
    ] {
      let sources = vec![(source, vec!["moc_widget.cpp".to_string()])];
      let error =
        plan_header_moc_inlines(root, &headers, &sources, &bin_entries, &examples, &tests).expect_err("disallowed owner");
      assert!(error.contains("shared src/ implementation files"), "{error}");
      assert!(error.contains("not binary entries, examples, or tests"), "{error}");
    }
  }

  #[test]
  fn plan_header_moc_inlines_aligns_ownership_with_bin_entry_set() {
    let tmp = TempDir::new("header-plan-bin-entry-set");
    let root = tmp.path();
    let headers = vec![root.join("src/widget.h")];

    let nested_shared = root.join("src/bin/sub/widget.cpp");
    let sources = vec![(nested_shared.clone(), vec!["moc_widget.cpp".to_string()])];
    let plan = plan_header_moc_inlines(root, &headers, &sources, &std::collections::HashSet::new(), &[], &[])
      .expect("nested shared source should be allowed");
    assert!(plan.suppressed_headers.contains(&root.join("src/widget.h")));
    assert_eq!(plan.assignments.len(), 1);
    assert_eq!(plan.assignments[0].source, nested_shared);

    let direct_bin = root.join("src/bin/tool.cpp");
    let direct_sources = vec![(direct_bin.clone(), vec!["moc_widget.cpp".to_string()])];
    let direct_bins = std::collections::HashSet::from([PathBuf::from("src/bin/tool.cpp")]);
    let error = plan_header_moc_inlines(root, &headers, &direct_sources, &direct_bins, &[], &[])
      .expect_err("direct bin entry should be rejected");
    assert!(error.contains("shared src/ implementation files"), "{error}");
    assert!(error.contains("src/bin/tool.cpp"), "{error}");

    let nested_bin = root.join("src/bin/sub/tool.cpp");
    let nested_sources = vec![(nested_bin.clone(), vec!["moc_widget.cpp".to_string()])];
    let nested_bins = std::collections::HashSet::from([nested_bin.clone()]);
    let error = plan_header_moc_inlines(root, &headers, &nested_sources, &nested_bins, &[], &[])
      .expect_err("explicit nested bin entry should be rejected");
    assert!(error.contains("shared src/ implementation files"), "{error}");
    assert!(error.contains("src/bin/sub/tool.cpp"), "{error}");

    let nested_a = root.join("src/bin/sub/a.cpp");
    let other = root.join("src/a.cpp");
    let duplicate_sources = vec![
      (nested_a.clone(), vec!["moc_widget.cpp".to_string()]),
      (other.clone(), vec!["moc_widget.cpp".to_string()]),
    ];
    let error = plan_header_moc_inlines(
      root,
      &headers,
      &duplicate_sources,
      &std::collections::HashSet::new(),
      &[],
      &[],
    )
    .expect_err("duplicate across shared sources");
    assert!(error.contains("Duplicate header MOC include"), "{error}");
    assert!(error.contains("src/bin/sub/a.cpp") && error.contains("src/a.cpp"), "{error}");
  }
}
