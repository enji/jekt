use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::cli::ResolvedBuildConfig;
use crate::manifest::{BinConfig, DepValue, Manifest};

pub(crate) const C_EXTS: &[&str] = &["c"];
pub(crate) const CPP_EXTS: &[&str] = &["cpp", "cc", "cxx", "c++", "C"];
pub(crate) const SOURCE_EXTS: &[&str] = &["c", "cpp", "cc", "cxx", "c++", "C"];
pub(crate) const HDR_EXTS: &[&str] = &["hpp", "hh", "hxx", "h++", "H", "h"];

#[derive(Debug, Default)]
pub(crate) struct ProjectFiles {
  pub(crate) src_sources: Vec<PathBuf>,            // src/**/*.{c,cc,cpp,cxx,...}
  pub(crate) bin_convention_sources: Vec<PathBuf>, // src/bin/*.{c,cc,cpp,cxx,...}
  pub(crate) moc_headers: Vec<PathBuf>,            // Headers containing Q_OBJECT / Q_GADGET / Q_NAMESPACE
  pub(crate) moc_inline: Vec<(PathBuf, String)>,   // C++ sources with Q_OBJECT and #include "<stem>.moc"
  pub(crate) ui_files: Vec<PathBuf>,               // *.ui
  pub(crate) qrc_files: Vec<PathBuf>,              // *.qrc
  pub(crate) example_sources: Vec<PathBuf>,        // examples/*.{c,cc,...} and examples/*/main.{c,cc,...}
  pub(crate) test_sources: Vec<PathBuf>,           // tests/**/*.{c,cc,cpp,cxx,...}
}

pub(crate) fn has_ext(path: &Path, exts: &[&str]) -> bool {
  path.extension().and_then(|e| e.to_str()).map(|ext| exts.contains(&ext)).unwrap_or(false)
}

pub(crate) fn is_c_file(path: &Path) -> bool {
  has_ext(path, C_EXTS)
}

pub(crate) fn is_cpp_file(path: &Path) -> bool {
  has_ext(path, CPP_EXTS)
}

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

pub(crate) fn looks_like_char_literal(chars: &std::iter::Peekable<std::str::Chars<'_>>) -> bool {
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

pub(crate) fn scan_cpp_source(content: &str) -> (String, String) {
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

pub(crate) fn is_qt_macro_ident(ident: &str) -> bool {
  matches!(ident, "Q_OBJECT" | "Q_GADGET" | "Q_NAMESPACE")
}

pub(crate) fn has_qt_macro_in_code(code: &str) -> bool {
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

pub(crate) fn find_inline_moc_include(code: &str, stem: &str) -> Option<String> {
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

pub(crate) fn normalize_glob_path(raw: &str) -> String {
  let sep = raw.replace('\\', "/");
  let mut parts = Vec::new();
  for part in sep.split('/') {
    if part.is_empty() || part == "." {
      continue;
    }
    parts.push(part);
  }
  parts.join("/")
}

pub(crate) fn glob_match(pattern: &str, path: &str) -> bool {
  fn matches(pat: &[char], text: &[char], i: usize, j: usize, memo: &mut [Vec<Option<bool>>]) -> bool {
    if let Some(result) = memo[i][j] {
      return result;
    }
    let result = if i == pat.len() {
      j == text.len()
    } else if pat[i] == '*' && i + 1 < pat.len() && pat[i + 1] == '*' {
      if i + 2 < pat.len() && pat[i + 2] == '/' {
        let mut matched = matches(pat, text, i + 3, j, memo);
        if !matched && let Some(slash) = text[j..].iter().position(|&ch| ch == '/') {
          matched = matches(pat, text, i, j + slash + 1, memo);
        }
        matched
      } else {
        matches(pat, text, i + 2, j, memo) || (j < text.len() && matches(pat, text, i, j + 1, memo))
      }
    } else if pat[i] == '*' {
      matches(pat, text, i + 1, j, memo) || (j < text.len() && text[j] != '/' && matches(pat, text, i, j + 1, memo))
    } else if pat[i] == '?' {
      j < text.len() && text[j] != '/' && matches(pat, text, i + 1, j + 1, memo)
    } else {
      j < text.len() && text[j] == pat[i] && matches(pat, text, i + 1, j + 1, memo)
    };
    memo[i][j] = Some(result);
    result
  }

  let pat: Vec<char> = pattern.chars().collect();
  let text: Vec<char> = path.chars().collect();
  let mut memo = vec![vec![None; text.len() + 1]; pat.len() + 1];
  matches(&pat, &text, 0, 0, &mut memo)
}

pub(crate) fn matches_dir_prefix(pattern: &str, path: &str) -> bool {
  if glob_match(pattern, path) {
    return true;
  }
  path.match_indices('/').any(|(idx, _)| glob_match(pattern, &path[..idx]))
}

pub(crate) fn is_path_excluded(project_dir: &Path, path: &Path, excludes: &[String]) -> bool {
  if excludes.is_empty() {
    return false;
  }
  let Ok(rel) = path.strip_prefix(project_dir) else {
    return false;
  };
  let rel = normalize_glob_path(&rel.to_string_lossy());
  if rel.is_empty() {
    return false;
  }
  excludes.iter().any(|pat| {
    let pat = pat.replace('\\', "/");
    let dir_prefix = pat.ends_with('/');
    let normalized = normalize_glob_path(&pat);
    if normalized.is_empty() || normalized == "." {
      return false;
    }
    if dir_prefix { matches_dir_prefix(&normalized, &rel) } else { glob_match(&normalized, &rel) }
  })
}

/// Discovers Cargo-style examples:
/// - `examples/<name>.{c,cc,cpp,cxx,...}` -> name = `<name>`
/// - `examples/<name>/main.{c,cc,cpp,cxx,...}` -> name = `<name>`
pub(crate) fn discover_example_targets(
  project_dir: &Path,
  target_dir: &Path,
  excludes: &[String],
) -> Vec<(String, PathBuf, PathBuf)> {
  let examples_dir = project_dir.join("examples");
  if !examples_dir.exists() {
    return Vec::new();
  }

  let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
  let Ok(entries) = fs::read_dir(&examples_dir) else {
    return Vec::new();
  };

  for entry in entries.filter_map(Result::ok) {
    let p = entry.path();
    if is_path_excluded(project_dir, &p, excludes) {
      continue;
    }
    if p.is_file() && has_ext(&p, SOURCE_EXTS) {
      if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
        found.insert(stem.to_string(), p);
      }
    } else if p.is_dir()
      && let Some(dir_name) = p.file_name().and_then(|s| s.to_str())
    {
      for ext in SOURCE_EXTS {
        let main_candidate = p.join(format!("main.{ext}"));
        if main_candidate.is_file() && !is_path_excluded(project_dir, &main_candidate, excludes) {
          found.entry(dir_name.to_string()).or_insert(main_candidate);
          break;
        }
      }
    }
  }

  found
    .into_iter()
    .map(|(name, src_path)| {
      let out_bin = target_dir.join("examples").join(&name);
      (name, src_path, out_bin)
    })
    .collect()
}

pub(crate) fn scan_project_files(project_dir: &Path, excludes: &[String]) -> ProjectFiles {
  let mut files = ProjectFiles::default();

  let is_ignored = |p: &Path| {
    p.file_name()
      .and_then(|n| n.to_str())
      .map(|n| matches!(n, "target" | ".git" | "build"))
      .unwrap_or(false)
      || is_path_excluded(project_dir, p, excludes)
  };

  // 1. Scan src/
  let src_dir = project_dir.join("src");
  let src_bin_dir = src_dir.join("bin");
  if src_dir.exists() {
    for entry in WalkDir::new(&src_dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
      let p = entry.path();
      if !p.is_file() {
        continue;
      }
      if has_ext(p, SOURCE_EXTS) {
        if p.parent() == Some(src_bin_dir.as_path()) {
          files.bin_convention_sources.push(p.to_path_buf());
        } else {
          files.src_sources.push(p.to_path_buf());
        }
        if is_cpp_file(p)
          && let Some(included) = detect_inline_moc(p)
        {
          files.moc_inline.push((p.to_path_buf(), included));
        }
      } else if has_ext(p, HDR_EXTS) {
        if contains_qt_macro(p) {
          files.moc_headers.push(p.to_path_buf());
        }
      } else if has_ext(p, &["ui"]) {
        files.ui_files.push(p.to_path_buf());
      } else if has_ext(p, &["qrc"]) {
        files.qrc_files.push(p.to_path_buf());
      }
    }
  }

  // 2. Scan include/ for Qt MOC headers
  let inc_dir = project_dir.join("include");
  if inc_dir.exists() {
    for entry in WalkDir::new(&inc_dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
      let p = entry.path();
      if p.is_file() && has_ext(p, HDR_EXTS) && contains_qt_macro(p) {
        files.moc_headers.push(p.to_path_buf());
      }
    }
  }

  // 3. Scan ui/ and resources/
  for extra_dir in ["ui", "resources"] {
    let dir = project_dir.join(extra_dir);
    if dir.exists() {
      for entry in WalkDir::new(&dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
        let p = entry.path();
        if !p.is_file() {
          continue;
        }
        if has_ext(p, &["ui"]) {
          files.ui_files.push(p.to_path_buf());
        } else if has_ext(p, &["qrc"]) {
          files.qrc_files.push(p.to_path_buf());
        }
      }
    }
  }

  // 4. Scan examples/
  let dummy_target = project_dir.join("target").join("dev");
  files.example_sources = discover_example_targets(project_dir, &dummy_target, excludes)
    .into_iter()
    .map(|(_, src, _)| src)
    .collect();

  // 5. Scan tests/
  let tests_dir = project_dir.join("tests");
  if tests_dir.exists() {
    for entry in WalkDir::new(&tests_dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
      let p = entry.path();
      if p.is_file() && has_ext(p, SOURCE_EXTS) {
        files.test_sources.push(p.to_path_buf());
      }
    }
  }

  files.src_sources.sort();
  files.bin_convention_sources.sort();
  files.moc_headers.sort();
  files.moc_inline.sort();
  files.moc_inline.dedup_by(|a, b| a.0 == b.0);
  files.ui_files.sort();
  files.qrc_files.sort();
  files.example_sources.sort();
  files.test_sources.sort();
  files
}

pub(crate) fn resolve_bin_targets(project_dir: &Path, manifest: &Manifest, files: &ProjectFiles) -> Vec<BinConfig> {
  let mut bin_cfgs: Vec<BinConfig> = manifest.bin.clone().unwrap_or_default();
  if bin_cfgs.is_empty() {
    for p in &files.src_sources {
      if p.file_stem().and_then(|s| s.to_str()) == Some("main") {
        let rel = p.strip_prefix(project_dir).unwrap_or(p);
        bin_cfgs.push(BinConfig {
          name: manifest.package.name.clone(),
          path: rel.display().to_string(),
          cflags: Vec::new(),
          cxxflags: Vec::new(),
          ldflags: Vec::new(),
        });
      }
    }
  }
  for p in &files.bin_convention_sources {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
    let rel = p.strip_prefix(project_dir).unwrap_or(p);
    bin_cfgs.push(BinConfig {
      name: stem.to_string(),
      path: rel.display().to_string(),
      cflags: Vec::new(),
      cxxflags: Vec::new(),
      ldflags: Vec::new(),
    });
  }
  bin_cfgs
}

pub(crate) fn resolve_example_targets(
  project_dir: &Path,
  target_dir: &Path,
  manifest: &Manifest,
  excludes: &[String],
) -> BTreeMap<String, (PathBuf, PathBuf)> {
  let mut example_entries: BTreeMap<String, (PathBuf, PathBuf)> = BTreeMap::new();
  for (ex_name, ex_src, ex_out) in discover_example_targets(project_dir, target_dir, excludes) {
    example_entries.insert(ex_name, (ex_src, ex_out));
  }
  if let Some(ref explicit_examples) = manifest.example {
    for ex in explicit_examples {
      let ex_src = project_dir.join(&ex.path);
      let ex_out = target_dir.join("examples").join(&ex.name);
      example_entries.insert(ex.name.clone(), (ex_src, ex_out));
    }
  }
  example_entries
}

pub(crate) fn resolve_test_targets(
  project_dir: &Path,
  target_dir: &Path,
  manifest: &Manifest,
  files: &ProjectFiles,
) -> BTreeMap<String, (PathBuf, PathBuf)> {
  let mut test_entries: BTreeMap<String, (PathBuf, PathBuf)> = BTreeMap::new();
  for t_src in &files.test_sources {
    let stem = t_src.file_stem().and_then(|s| s.to_str()).unwrap_or("test").to_string();
    let t_out = target_dir.join("tests").join(&stem);
    test_entries.insert(stem, (t_src.clone(), t_out));
  }
  if let Some(ref explicit_tests) = manifest.test {
    for t in explicit_tests {
      let t_src = project_dir.join(&t.path);
      let t_out = target_dir.join("tests").join(&t.name);
      test_entries.insert(t.name.clone(), (t_src, t_out));
    }
  }
  test_entries
}

pub(crate) fn compute_state_fingerprint(
  root_dir: &Path,
  cfg: &ResolvedBuildConfig,
  visited: &mut HashSet<PathBuf>,
) -> Result<String, String> {
  let mut hasher = DefaultHasher::new();
  cfg.profile.hash(&mut hasher);
  cfg.features.hash(&mut hasher);
  cfg.no_default_features.hash(&mut hasher);
  cfg.cli_cc.hash(&mut hasher);
  cfg.cli_cxx.hash(&mut hasher);
  cfg.pkgconf_bin.hash(&mut hasher);

  fn hash_project_tree(dir: &Path, hasher: &mut DefaultHasher, visited: &mut HashSet<PathBuf>) -> Result<(), String> {
    let canon = fs::canonicalize(dir).map_err(|e| format!("Failed to resolve path ({}): {e}", dir.display()))?;
    if !visited.insert(canon.clone()) {
      return Ok(());
    }

    let toml_path = canon.join("Jekt.toml");
    let toml_text =
      fs::read_to_string(&toml_path).map_err(|e| format!("Failed to read Jekt.toml ({}): {e}", toml_path.display()))?;
    canon.hash(hasher);
    toml_text.hash(hasher);

    let manifest_opt = toml::from_str::<Manifest>(&toml_text).ok();
    let excludes = manifest_opt.as_ref().and_then(|m| m.build.as_ref()).map(|b| b.exclude.clone()).unwrap_or_default();

    let files = scan_project_files(&canon, &excludes);
    files.src_sources.hash(hasher);
    files.bin_convention_sources.hash(hasher);
    files.moc_headers.hash(hasher);
    files.moc_inline.hash(hasher);
    files.ui_files.hash(hasher);
    files.qrc_files.hash(hasher);
    files.example_sources.hash(hasher);
    files.test_sources.hash(hasher);

    if let Some(manifest) = manifest_opt
      && let Some(ws) = manifest.workspace_dependencies
    {
      for dep in ws.values() {
        if let DepValue::Detailed(detail) = dep
          && let Some(rel_path) = &detail.path
        {
          hash_project_tree(&canon.join(rel_path), hasher, visited)?;
        }
      }
    }
    Ok(())
  }

  hash_project_tree(root_dir, &mut hasher, visited)?;
  Ok(format!("{:016x}", hasher.finish()))
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::path::{Path, PathBuf};

  use super::*;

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

  fn parse_manifest(raw: &str) -> Manifest {
    toml::from_str(raw).expect("parse test manifest")
  }

  #[test]
  fn resolve_bin_targets_merges_conventions_and_explicit_bins() {
    let project_dir = Path::new("/tmp/jekt-resolve-bins");
    let files = ProjectFiles {
      src_sources: vec![project_dir.join("src/main.cc")],
      bin_convention_sources: vec![project_dir.join("src/bin/tool.cc")],
      ..Default::default()
    };

    let inferred = resolve_bin_targets(project_dir, &parse_manifest("[package]\nname = \"demo\"\n"), &files);
    let inferred_names: Vec<&str> = inferred.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(inferred_names, vec!["demo", "tool"]);
    assert_eq!(inferred[0].path, "src/main.cc");
    assert_eq!(inferred[1].path, "src/bin/tool.cc");

    let explicit_manifest =
      parse_manifest("[package]\nname = \"demo\"\n\n[[bin]]\nname = \"custom\"\npath = \"src/custom.cc\"\n");
    let explicit = resolve_bin_targets(project_dir, &explicit_manifest, &files);
    let explicit_names: Vec<&str> = explicit.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(explicit_names, vec!["custom", "tool"]);
  }

  #[test]
  fn resolve_example_targets_includes_discovered_and_explicit_entries() {
    let tmp = TempDir::new("resolve-examples");
    write_file(&tmp.path().join("examples/auto.cc"), "int main() { return 0; }\n");
    write_file(&tmp.path().join("examples/nested/main.cc"), "int main() { return 0; }\n");
    write_file(&tmp.path().join("override.cc"), "int main() { return 1; }\n");
    write_file(&tmp.path().join("custom.cc"), "int main() { return 2; }\n");
    let manifest = parse_manifest(
      "[package]\nname = \"demo\"\n\n[[example]]\nname = \"custom\"\npath = \"custom.cc\"\n\n[[example]]\nname = \"auto\"\npath = \"override.cc\"\n",
    );
    let target_dir = tmp.path().join("target/dev");
    let entries = resolve_example_targets(tmp.path(), &target_dir, &manifest, &[]);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries["auto"].0, tmp.path().join("override.cc"));
    assert_eq!(entries["auto"].1, target_dir.join("examples/auto"));
    assert_eq!(entries["custom"].0, tmp.path().join("custom.cc"));
    assert_eq!(entries["nested"].0, tmp.path().join("examples/nested/main.cc"));
    assert_eq!(entries["nested"].1, target_dir.join("examples/nested"));
  }

  #[test]
  fn resolve_test_targets_includes_explicit_and_overrides_stem_entries() {
    let project_dir = Path::new("/tmp/jekt-resolve-tests");
    let target_dir = Path::new("/tmp/jekt-resolve-tests/target/dev");
    let files = ProjectFiles {
      test_sources: vec![project_dir.join("tests/basic_test.cc"), project_dir.join("tests/other.cc")],
      ..Default::default()
    };
    let manifest = parse_manifest(
      "[package]\nname = \"demo\"\n\n[[test]]\nname = \"explicit\"\npath = \"tests/custom.cc\"\n\n[[test]]\nname = \"basic_test\"\npath = \"tests/override.cc\"\n",
    );
    let entries = resolve_test_targets(project_dir, target_dir, &manifest, &files);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries["basic_test"].0, project_dir.join("tests/override.cc"));
    assert_eq!(entries["basic_test"].1, target_dir.join("tests/basic_test"));
    assert_eq!(entries["explicit"].0, project_dir.join("tests/custom.cc"));
    assert_eq!(entries["explicit"].1, target_dir.join("tests/explicit"));
    assert_eq!(entries["other"].0, project_dir.join("tests/other.cc"));
  }

  #[test]
  fn is_path_excluded_matches_project_relative_posix_globs() {
    let project_dir = Path::new("/proj");
    let excluded = |rel: &str, patterns: &[&str]| {
      let path = project_dir.join(rel);
      let excludes: Vec<String> = patterns.iter().map(|pattern| (*pattern).to_string()).collect();
      is_path_excluded(project_dir, &path, &excludes)
    };

    assert!(excluded("src/a.cc", &["src/*.cc"]));
    assert!(!excluded("src/sub/a.cc", &["src/*.cc"]));
    assert!(excluded("src/wip.cc", &["src/**/wip.cc"]));
    assert!(excluded("src/a/b/wip.cc", &["src/**/wip.cc"]));
    assert!(excluded("src/a/b/leaf.cc", &["src/**"]));
    assert!(!excluded("other/a/b/leaf.cc", &["src/**"]));
    assert!(excluded("src/foo.cc", &["src/f?o.cc"]));
    assert!(!excluded("src/fo.cc", &["src/f?o.cc"]));
    assert!(!excluded("src/f/oo.cc", &["src/f?o.cc"]));
    assert!(excluded("src/gen", &["src/gen/"]));
    assert!(excluded("src/gen/a.cc", &["src/gen/"]));
    assert!(!excluded("src/generated/a.cc", &["src/gen/"]));
    assert!(excluded("src/gen2", &["src/gen*/"]));
    assert!(excluded("src/generated/a.cc", &["src/gen*/"]));
    assert!(!excluded("src/builder.cc", &["build"]));
    assert!(!excluded("src/generated/a.cc", &["src/gen"]));
    assert!(!excluded("src/a.cc", &["", ".", "./"]));
    assert!(excluded(r"src\gen\file.cc", &["src/gen/"]));
    assert!(excluded("src/gen/file.cc", &[r"src\gen\"]));
    assert!(excluded("./src//gen//file.cc", &["src/gen/"]));
    assert!(excluded("src/日本語.cc", &["src/日本語.cc"]));
    assert!(excluded("src/日本語.cc", &["src/*.cc"]));
    assert!(excluded("src/日.cc", &["src/?.cc"]));
    assert!(!is_path_excluded(
      project_dir,
      Path::new("/other/src/a.cc"),
      &["**".to_string()]
    ));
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
