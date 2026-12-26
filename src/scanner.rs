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

pub(crate) fn exe_filename(name: &str) -> String {
  let suffix = std::env::consts::EXE_SUFFIX;
  if suffix.is_empty() || name.ends_with(suffix) {
    name.to_string()
  } else {
    format!("{name}{suffix}")
  }
}

#[derive(Debug, Default)]
pub(crate) struct ProjectFiles {
  pub(crate) src_sources: Vec<PathBuf>,                        // src/**/*.{c,cc,cpp,cxx,...}
  pub(crate) bin_convention_sources: Vec<PathBuf>,             // src/bin/*.{c,cc,cpp,cxx,...}
  pub(crate) moc_headers: Vec<PathBuf>,                        // Headers containing Q_OBJECT / Q_GADGET / Q_NAMESPACE
  pub(crate) moc_header_includes: Vec<(PathBuf, Vec<String>)>, // C++ sources including moc_<stem>.cpp
  pub(crate) moc_inline: Vec<(PathBuf, String)>,               // C++ sources with Q_OBJECT and #include "<stem>.moc"
  pub(crate) ui_files: Vec<PathBuf>,                           // *.ui
  pub(crate) qrc_files: Vec<PathBuf>,                          // *.qrc
  pub(crate) example_sources: Vec<PathBuf>,                    // examples/*.{c,cc,...} and examples/*/main.{c,cc,...}
  pub(crate) test_sources: Vec<PathBuf>,                       // tests/**/*.{c,cc,cpp,cxx,...}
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
      let out_bin = target_dir.join("examples").join(exe_filename(&name));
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
        if is_cpp_file(p) {
          if let Some(included) = crate::qt::detect_inline_moc(p) {
            files.moc_inline.push((p.to_path_buf(), included));
          }
          let header_includes = crate::qt::detect_header_moc_includes(p);
          if !header_includes.is_empty() {
            files.moc_header_includes.push((p.to_path_buf(), header_includes));
          }
        }
      } else if has_ext(p, HDR_EXTS) {
        if crate::qt::contains_qt_macro(p) {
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
      if p.is_file() && has_ext(p, HDR_EXTS) && crate::qt::contains_qt_macro(p) {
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
  let example_sources: Vec<PathBuf> = discover_example_targets(project_dir, &dummy_target, excludes)
    .into_iter()
    .map(|(_, src, _)| src)
    .collect();
  for src in &example_sources {
    if is_cpp_file(src) {
      if let Some(included) = crate::qt::detect_inline_moc(src) {
        files.moc_inline.push((src.clone(), included));
      }
      let header_includes = crate::qt::detect_header_moc_includes(src);
      if !header_includes.is_empty() {
        files.moc_header_includes.push((src.clone(), header_includes));
      }
    }
  }
  files.example_sources = example_sources;

  // 5. Scan tests/
  let tests_dir = project_dir.join("tests");
  if tests_dir.exists() {
    for entry in WalkDir::new(&tests_dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
      let p = entry.path();
      if p.is_file() && has_ext(p, SOURCE_EXTS) {
        files.test_sources.push(p.to_path_buf());
        if is_cpp_file(p) {
          if let Some(included) = crate::qt::detect_inline_moc(p) {
            files.moc_inline.push((p.to_path_buf(), included));
          }
          let header_includes = crate::qt::detect_header_moc_includes(p);
          if !header_includes.is_empty() {
            files.moc_header_includes.push((p.to_path_buf(), header_includes));
          }
        }
      }
    }
  }

  files.src_sources.sort();
  files.bin_convention_sources.sort();
  files.moc_headers.sort();
  files.moc_headers.dedup();
  files.moc_header_includes.sort_by(|left, right| left.0.cmp(&right.0));
  files.moc_header_includes.dedup_by(|left, right| left.0 == right.0);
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
          path: rel.display().to_string().replace('\\', "/"),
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
      path: rel.display().to_string().replace('\\', "/"),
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
      let ex_out = target_dir.join("examples").join(exe_filename(&ex.name));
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
    let t_out = target_dir.join("tests").join(exe_filename(&stem));
    test_entries.insert(stem, (t_src.clone(), t_out));
  }
  if let Some(ref explicit_tests) = manifest.test {
    for t in explicit_tests {
      let t_src = project_dir.join(&t.path);
      let t_out = target_dir.join("tests").join(exe_filename(&t.name));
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
    files.moc_header_includes.hash(hasher);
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
  use std::collections::HashSet;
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
    assert_eq!(entries["auto"].1, target_dir.join("examples").join(exe_filename("auto")));
    assert_eq!(entries["custom"].0, tmp.path().join("custom.cc"));
    assert_eq!(entries["nested"].0, tmp.path().join("examples/nested/main.cc"));
    assert_eq!(entries["nested"].1, target_dir.join("examples").join(exe_filename("nested")));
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
    assert_eq!(
      entries["basic_test"].1,
      target_dir.join("tests").join(exe_filename("basic_test"))
    );
    assert_eq!(entries["explicit"].0, project_dir.join("tests/custom.cc"));
    assert_eq!(entries["explicit"].1, target_dir.join("tests").join(exe_filename("explicit")));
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
  fn scan_project_files_detects_inline_moc_in_examples_and_tests() {
    let tmp = TempDir::new("qt-inline-scan");
    let root = tmp.path();
    write_file(
      &root.join("examples/demo.cpp"),
      "class D { Q_OBJECT };\n#include \"demo.moc\"\n",
    );
    write_file(
      &root.join("examples/sub_demo/main.cpp"),
      "class S { Q_OBJECT };\n#include \"main.moc\"\n",
    );
    write_file(&root.join("examples/ignore.c"), "Q_OBJECT\n#include \"ignore.moc\"\n");
    write_file(
      &root.join("tests/qt_test.cpp"),
      "class T { Q_OBJECT };\n#include \"qt_test.moc\"\n",
    );
    write_file(
      &root.join("tests/sub/nested.cpp"),
      "class N { Q_OBJECT };\n#include \"nested.moc\"\n",
    );
    write_file(&root.join("tests/ignore.c"), "Q_OBJECT\n#include \"ignore.moc\"\n");

    let files = scan_project_files(root, &[]);
    assert_eq!(
      files.moc_inline,
      vec![
        (root.join("examples/demo.cpp"), "demo.moc".to_string()),
        (root.join("examples/sub_demo/main.cpp"), "main.moc".to_string()),
        (root.join("tests/qt_test.cpp"), "qt_test.moc".to_string()),
        (root.join("tests/sub/nested.cpp"), "nested.moc".to_string()),
      ]
    );
    assert!(files.moc_inline.windows(2).all(|pair| pair[0].0 < pair[1].0));
  }

  #[test]
  fn compute_state_fingerprint_tracks_inline_moc_in_examples_and_tests() {
    let tmp = TempDir::new("qt-inline-fp");
    let root = tmp.path();
    write_file(&root.join("Jekt.toml"), "[package]\nname = \"fp\"\nversion = \"0.1.0\"\n");
    let cfg = ResolvedBuildConfig {
      profile: "dev".to_string(),
      features: Vec::new(),
      no_default_features: false,
      force_regen: false,
      pkgconf_bin: "pkgconf".to_string(),
      cli_cc: None,
      cli_cxx: None,
    };
    let fingerprint = || {
      let mut visited = HashSet::new();
      compute_state_fingerprint(root, &cfg, &mut visited).expect("compute fingerprint")
    };

    let example = root.join("examples/demo.cpp");
    write_file(&example, "#include \"demo.moc\"\n");
    let example_without_macro = fingerprint();
    write_file(&example, "class D { Q_OBJECT };\n#include \"demo.moc\"\n");
    let example_with_macro = fingerprint();
    assert_ne!(example_without_macro, example_with_macro);
    write_file(&example, "#include \"demo.moc\"\n");
    assert_eq!(fingerprint(), example_without_macro);

    let test = root.join("tests/qt_test.cpp");
    write_file(&test, "class T { Q_OBJECT };\n");
    let test_without_include = fingerprint();
    write_file(&test, "class T { Q_OBJECT };\n#include \"qt_test.moc\"\n");
    let test_with_include = fingerprint();
    assert_ne!(test_without_include, test_with_include);
    write_file(&test, "class T { Q_OBJECT };\n");
    assert_eq!(fingerprint(), test_without_include);
  }

  #[test]
  fn scan_project_files_collects_header_moc_includes_and_dedups_headers() {
    let tmp = TempDir::new("header-moc-scan");
    let root = tmp.path();
    write_file(&root.join("src/widget.h"), "class W { Q_OBJECT };\n");
    write_file(&root.join("include/other.hpp"), "class O { Q_GADGET };\n");
    write_file(&root.join("src/plain.h"), "class P {};\n");
    write_file(&root.join("src/widget.cpp"), "#include \"moc_widget.cpp\"\n");
    write_file(&root.join("examples/demo.cpp"), "#include \"moc_widget.cpp\"\n");
    write_file(&root.join("tests/sub/test.cpp"), "#include \"moc_widget.cpp\"\n");
    write_file(&root.join("tests/ignore.c"), "#include \"moc_widget.cpp\"\n");

    let files = scan_project_files(root, &[]);
    assert_eq!(
      files.moc_headers,
      vec![root.join("include/other.hpp"), root.join("src/widget.h")]
    );
    assert!(files.moc_headers.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(
      files.moc_header_includes,
      vec![
        (root.join("examples/demo.cpp"), vec!["moc_widget.cpp".to_string()]),
        (root.join("src/widget.cpp"), vec!["moc_widget.cpp".to_string()]),
        (root.join("tests/sub/test.cpp"), vec!["moc_widget.cpp".to_string()]),
      ]
    );
  }

  #[test]
  fn compute_state_fingerprint_tracks_header_moc_includes() {
    let tmp = TempDir::new("header-moc-fp");
    let root = tmp.path();
    write_file(&root.join("Jekt.toml"), "[package]\nname = \"hfp\"\nversion = \"0.1.0\"\n");
    let cfg = ResolvedBuildConfig {
      profile: "dev".to_string(),
      features: Vec::new(),
      no_default_features: false,
      force_regen: false,
      pkgconf_bin: "pkgconf".to_string(),
      cli_cc: None,
      cli_cxx: None,
    };
    let fingerprint = || {
      let mut visited = HashSet::new();
      compute_state_fingerprint(root, &cfg, &mut visited).expect("compute fingerprint")
    };
    let header = root.join("src/widget.h");
    let source = root.join("src/widget.cpp");
    write_file(&header, "class W {};\n");
    write_file(&source, "int widget() { return 1; }\n");
    let initial = fingerprint();

    write_file(&header, "class W { Q_OBJECT };\n");
    let with_macro = fingerprint();
    assert_ne!(with_macro, initial);

    write_file(&source, "int widget() { return 1; }\n#include \"moc_widget.cpp\"\n");
    let with_include = fingerprint();
    assert_ne!(with_include, with_macro);

    write_file(&source, "int widget() { return 1; }\n");
    assert_eq!(fingerprint(), with_macro);
    write_file(&header, "class W {};\n");
    assert_eq!(fingerprint(), initial);
  }

  #[test]
  fn exe_filename_appends_platform_suffix_once() {
    let suffix = std::env::consts::EXE_SUFFIX;
    let bare = exe_filename("tool");
    assert_eq!(bare, format!("tool{suffix}"));
    assert_eq!(exe_filename(&bare), bare);
  }
}
