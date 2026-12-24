use std::fs;
use std::path::{Component, Path, PathBuf};

use toml_edit::{DocumentMut, InlineTable, Item, Key, Table, Value, table};

use crate::cli::{PkgAddArgs, PkgRemoveArgs};
use crate::lockfile::{
  LOCKFILE_NAME, LockSource, LockedPackage, canonicalize_lockfile, manifest_require_names, normalize_requires, parse_lockfile,
  render_lockfile,
};
use crate::manifest::{Manifest, effective_export_pc, load_manifest, translate_version_req};
use crate::pkgconf::{query_modversion, query_requires, resolve_pkgconf_bin};
use crate::scanner::scan_project_files;

const DEP_TABLES: [&str; 4] = [
  "dependencies",
  "private-dependencies",
  "dev-dependencies",
  "workspace-dependencies",
];

fn lockfile_exists(cwd: &Path) -> bool {
  cwd.join(LOCKFILE_NAME).is_file()
}

fn load_lockfile_for_edit(cwd: &Path) -> Option<(PathBuf, crate::lockfile::Lockfile)> {
  let path = cwd.join(LOCKFILE_NAME);
  let raw = match fs::read_to_string(&path) {
    Ok(raw) => raw,
    Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
    Err(err) => {
      eprintln!("warning: failed to read {LOCKFILE_NAME}; leaving it untouched: {err}");
      return None;
    }
  };
  match parse_lockfile(&raw) {
    Ok(lockfile) => Some((path, lockfile)),
    Err(err) => {
      eprintln!("warning: failed to update {LOCKFILE_NAME}; leaving it untouched: {err}");
      None
    }
  }
}

fn upsert_locked_package(cwd: &Path, package: LockedPackage) {
  let Some((path, mut lockfile)) = load_lockfile_for_edit(cwd) else {
    return;
  };
  if let Some(existing) = lockfile.packages.iter_mut().find(|item| item.name == package.name) {
    *existing = package;
  } else {
    lockfile.packages.push(package);
  }
  let rendered = render_lockfile(&canonicalize_lockfile(lockfile));
  if let Err(err) = fs::write(&path, rendered) {
    eprintln!("warning: failed to write {LOCKFILE_NAME}: {err}");
  }
}

fn remove_locked_packages(cwd: &Path, names: &[String]) {
  let Some((path, mut lockfile)) = load_lockfile_for_edit(cwd) else {
    return;
  };
  let before = lockfile.packages.len();
  lockfile.packages.retain(|package| !names.iter().any(|name| name == &package.name));
  if lockfile.packages.len() == before {
    return;
  }
  let rendered = render_lockfile(&canonicalize_lockfile(lockfile));
  if let Err(err) = fs::write(&path, rendered) {
    eprintln!("warning: failed to write {LOCKFILE_NAME}: {err}");
  }
}

fn note_lock_untouched_for_no_verify(cwd: &Path) {
  if lockfile_exists(cwd) {
    eprintln!("note: --no-verify skipped updating {LOCKFILE_NAME}");
  }
}

pub(crate) fn parse_pkg_spec(spec: &str) -> Result<(String, Option<String>), String> {
  let (name, req) = match spec.split_once('@') {
    Some((name, req)) => {
      if name.is_empty() || name.chars().any(char::is_whitespace) {
        return Err(format!(
          "Invalid package specification '{spec}': name must be non-empty and contain no whitespace"
        ));
      }
      if req.trim().is_empty() {
        return Err(format!(
          "Invalid package specification '{spec}': version requirement after '@' is empty"
        ));
      }
      (name.to_string(), Some(req.to_string()))
    }
    None => {
      if spec.is_empty() || spec.chars().any(char::is_whitespace) {
        return Err(format!(
          "Invalid package specification '{spec}': name must be non-empty and contain no whitespace"
        ));
      }
      (spec.to_string(), None)
    }
  };
  Ok((name, req))
}

fn is_safe_detected_version(version: &str) -> bool {
  if version.is_empty() || version.chars().any(char::is_whitespace) || version.contains(':') || version.contains(',') {
    return false;
  }
  let Some(first) = version.chars().next() else {
    return false;
  };
  if !first.is_ascii_digit() {
    return false;
  }
  let mut has_dot = false;
  for ch in version.chars() {
    match ch {
      '.' => has_dot = true,
      '0'..='9' | 'A'..='Z' | 'a'..='z' | '+' | '-' | '_' | '~' => {}
      _ => return false,
    }
  }
  has_dot
}

pub(crate) fn choose_version_req(detected_version: &str) -> (String, Option<String>) {
  let trimmed = detected_version.trim();
  if is_safe_detected_version(trimmed) {
    let req = format!(">= {trimmed}");
    if !translate_version_req(Some(&req)).is_empty() {
      return (req, None);
    }
  }
  (
    String::new(),
    Some(format!(
      "warning: detected version '{detected_version}' is not a dotted numeric version; using an unconstrained dependency"
    )),
  )
}

pub(crate) fn validate_version_req(req: &str) -> Result<(), String> {
  if req.trim().is_empty() {
    return Err("Version requirement cannot be empty".to_string());
  }
  for part in req.split(',').map(str::trim).filter(|part| !part.is_empty()) {
    if let Some(ver) = part.strip_prefix('^') {
      let ver = ver.trim();
      if ver.is_empty()
        || ver.chars().any(char::is_whitespace)
        || ver.contains(':')
        || ver.contains('@')
        || ver.contains('*')
        || !ver.split(['.', '-']).any(|num| num.parse::<u64>().is_ok())
      {
        return Err(format!("Unsupported version requirement '{part}'"));
      }
    } else {
      let rest = part
        .strip_prefix(">=")
        .or_else(|| part.strip_prefix("<="))
        .or_else(|| part.strip_prefix('>'))
        .or_else(|| part.strip_prefix('<'))
        .or_else(|| part.strip_prefix('='))
        .unwrap_or(part)
        .trim();
      if rest.is_empty()
        || rest.chars().any(char::is_whitespace)
        || rest.contains(':')
        || rest.contains(',')
        || rest.contains('<')
        || rest.contains('>')
        || rest.contains('=')
        || rest.contains('@')
        || rest.contains('^')
        || rest.contains('*')
      {
        return Err(format!("Unsupported version requirement '{part}'"));
      }
    }
  }
  if translate_version_req(Some(req)).is_empty() {
    return Err(format!("Unsupported version requirement '{req}'"));
  }
  Ok(())
}

pub(crate) fn detect_qt_module(name: &str) -> Option<(String, String)> {
  for (prefix, version) in [("Qt5", "5"), ("Qt6", "6")] {
    if let Some(rest) = name.strip_prefix(prefix) {
      let mut chars = rest.chars();
      if let Some(first) = chars.next()
        && first.is_ascii_uppercase()
        && chars.all(|ch| ch.is_ascii_alphanumeric())
      {
        return Some((version.to_string(), rest.to_string()));
      }
    }
  }
  None
}

pub(crate) fn relative_path_between(from_dir: &Path, to_dir: &Path) -> String {
  let from: Vec<_> = from_dir.components().collect();
  let to: Vec<_> = to_dir.components().collect();
  let mut common = 0;
  while common < from.len() && common < to.len() && from[common] == to[common] {
    common += 1;
  }
  let mut parts = Vec::new();
  for component in &from[common..] {
    if matches!(component, Component::Normal(_)) {
      parts.push("..".to_string());
    }
  }
  for component in &to[common..] {
    if let Component::Normal(part) = component {
      parts.push(part.to_string_lossy().into_owned());
    }
  }
  if parts.is_empty() { ".".to_string() } else { parts.join("/") }
}

fn dependency_item(version_req: &str, optional: bool) -> Item {
  if optional {
    let mut inline = InlineTable::new();
    if !version_req.is_empty() {
      inline.insert("version", Value::from(version_req.to_string()));
    }
    inline.insert("optional", Value::from(true));
    Item::Value(Value::InlineTable(inline))
  } else {
    toml_edit::value(version_req.to_string())
  }
}

fn workspace_item(path: &str) -> Item {
  let mut inline = InlineTable::new();
  inline.insert("path", Value::from(path.to_string()));
  Item::Value(Value::InlineTable(inline))
}

fn table_name_for_add(args: &PkgAddArgs) -> &'static str {
  if args.path.is_some() {
    "workspace-dependencies"
  } else if args.dev {
    "dev-dependencies"
  } else if args.private {
    "private-dependencies"
  } else {
    "dependencies"
  }
}

fn ensure_table<'a>(doc: &'a mut DocumentMut, table_name: &str) -> Result<&'a mut Table, String> {
  if !doc.contains_key(table_name) {
    doc.insert(table_name, table());
  }
  doc
    .get_mut(table_name)
    .and_then(Item::as_table_mut)
    .ok_or_else(|| format!("[{table_name}] is not a TOML table"))
}

fn insert_table_item(table: &mut Table, name: &str, item: Item) {
  if name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-') {
    table.insert(name, item);
  } else if let Ok(keys) = Key::parse(&format!("'{name}'"))
    && let Some(key) = keys.first()
  {
    table.insert_formatted(key, item);
  } else {
    table.insert(name, item);
  }
}

fn warn_qt_add(manifest: &Manifest, name: &str) {
  let Some((version, module)) = detect_qt_module(name) else {
    return;
  };
  let configured = manifest
    .qt
    .as_ref()
    .is_some_and(|qt| qt.version == version && qt.modules.iter().any(|item| item == &module));
  if configured {
    eprintln!("warning: {name} duplicates [qt].modules in Jekt.toml; [qt] already configures Qt codegen for {module}");
  } else {
    eprintln!(
      "warning: {name} is a Qt module; Jekt's [qt] section activates moc/uic/rcc codegen.\nAdd or update:\n\n[qt]\nenabled = true\nversion = \"{version}\"\nmodules = [\"{module}\"]\n"
    );
  }
}

fn load_editable_manifest(cwd: &Path) -> Result<(PathBuf, String, Manifest, DocumentMut), String> {
  let manifest_path = cwd.join("Jekt.toml");
  if !manifest_path.is_file() {
    return Err("Jekt.toml not found in current directory".to_string());
  }
  let raw = fs::read_to_string(&manifest_path).map_err(|e| format!("Failed to read Jekt.toml: {e}"))?;
  let manifest: Manifest = toml::from_str(&raw).map_err(|e| format!("Failed to parse Jekt.toml: {e}"))?;
  let doc: DocumentMut = raw.parse().map_err(|e| format!("Failed to parse Jekt.toml for editing: {e}"))?;
  Ok((manifest_path, raw, manifest, doc))
}

pub(crate) fn run_pkg_add(cwd: &Path, args: &PkgAddArgs) -> Result<(), String> {
  let (manifest_path, _raw, manifest, mut doc) = load_editable_manifest(cwd)?;
  let table_name = table_name_for_add(args);
  let mut lock_package: Option<LockedPackage> = None;

  let (name, new_item) = if let Some(target_dir_arg) = args.path.as_deref() {
    if args.dev || args.private || args.optional {
      return Err("--path cannot be combined with --dev, --private, or --optional".to_string());
    }
    if !target_dir_arg.exists() || !target_dir_arg.is_dir() {
      return Err(format!(
        "--path target '{}' does not exist or is not a directory",
        target_dir_arg.display()
      ));
    }
    let target_dir = fs::canonicalize(target_dir_arg)
      .map_err(|e| format!("Failed to resolve --path target '{}': {e}", target_dir_arg.display()))?;
    let cwd_canon = fs::canonicalize(cwd).map_err(|e| format!("Failed to resolve current directory: {e}"))?;
    if target_dir == cwd_canon {
      return Err("Cannot add the current project as its own workspace dependency".to_string());
    }
    let target_toml = target_dir.join("Jekt.toml");
    if !target_toml.is_file() {
      return Err("pkg-add --path accepts .pc-exporting Jekt projects only; use PKG_CONFIG_PATH / --with-path for standalone .pc directories".to_string());
    }
    let target_manifest = load_manifest(&target_dir).map_err(|e| format!("Failed to parse {}: {e}", target_toml.display()))?;
    let excludes = target_manifest.build.as_ref().map(|build| build.exclude.clone()).unwrap_or_default();
    let files = scan_project_files(&target_dir, &excludes);
    let has_lib = target_manifest.lib.is_some()
      || files.src_sources.iter().any(|path| path.file_stem().and_then(|stem| stem.to_str()) == Some("lib"));
    let lib_cfg = target_manifest.lib.clone().unwrap_or_default();
    if !has_lib {
      return Err(format!("--path target '{}' has no library target", target_dir.display()));
    }
    if !effective_export_pc(has_lib, target_manifest.lib.as_ref()) {
      return Err(format!(
        "--path target '{}' does not export a .pc file (enable [lib] export-pc = true)",
        target_dir.display()
      ));
    }
    let pc_name = lib_cfg.name.as_deref().unwrap_or(&target_manifest.package.name).to_string();
    if let Some(spec) = args.spec.as_deref() {
      let (provided_name, provided_req) = parse_pkg_spec(spec)?;
      if provided_req.is_some() {
        return Err("--path does not accept @<version> requirements".to_string());
      }
      if provided_name != pc_name {
        return Err(format!(
          "--path target exports package '{pc_name}', which does not match requested name '{provided_name}'"
        ));
      }
    }
    let rel = relative_path_between(&cwd_canon, &target_dir);
    if !args.no_verify {
      lock_package = Some(LockedPackage {
        name: pc_name.clone(),
        source: LockSource::Workspace,
        version: target_manifest.package.version.clone(),
        path: Some(rel.clone()),
        requires: manifest_require_names(&target_manifest, &[], false),
      });
    }
    (pc_name, workspace_item(&rel))
  } else {
    let Some(spec) = args.spec.as_deref() else {
      return Err("Missing package specification: use <NAME> or <NAME>@<REQ>".to_string());
    };
    let (name, explicit_req) = parse_pkg_spec(spec)?;
    let pkgconf_bin = resolve_pkgconf_bin(args.pkgconf.as_deref(), cwd);
    let version_req = if let Some(req) = explicit_req {
      validate_version_req(&req)?;
      if !args.no_verify {
        let version = query_modversion(&pkgconf_bin, &args.with_path, &name)?;
        println!("Detected {name} version: {version}");
        let requires = normalize_requires(&query_requires(&pkgconf_bin, &args.with_path, &name)?);
        lock_package = Some(LockedPackage {
          name: name.clone(),
          source: LockSource::PkgConf,
          version,
          path: None,
          requires,
        });
      }
      req
    } else if args.no_verify {
      String::new()
    } else {
      let version = query_modversion(&pkgconf_bin, &args.with_path, &name)?;
      println!("Detected {name} version: {version}");
      let (req, warning) = choose_version_req(&version);
      if let Some(warning) = warning {
        eprintln!("{warning}");
      }
      let requires = normalize_requires(&query_requires(&pkgconf_bin, &args.with_path, &name)?);
      lock_package = Some(LockedPackage {
        name: name.clone(),
        source: LockSource::PkgConf,
        version,
        path: None,
        requires,
      });
      req
    };
    (name, dependency_item(&version_req, args.optional))
  };

  warn_qt_add(&manifest, &name);

  let existing_other = DEP_TABLES
    .iter()
    .copied()
    .find(|table| *table != table_name && doc.get(table).and_then(Item::as_table).and_then(|t| t.get(&name)).is_some());
  if let Some(other) = existing_other {
    return Err(format!(
      "Dependency '{name}' already exists in [{other}]; use `jekt pkg-remove` first"
    ));
  }

  let new_repr = new_item.to_string().trim().to_string();
  let existing_same = doc
    .get(table_name)
    .and_then(Item::as_table)
    .and_then(|table| table.get(&name))
    .map(|item| item.to_string().trim().to_string());

  if let Some(existing) = existing_same {
    if existing == new_repr {
      println!("Already up to date: {name} in [{table_name}]");
      if !args.dry_run {
        if args.no_verify {
          note_lock_untouched_for_no_verify(cwd);
        } else if let Some(package) = lock_package {
          upsert_locked_package(cwd, package);
        }
      }
      return Ok(());
    }
    if args.dry_run {
      println!("[dry-run] update {name} in [{table_name}] = {new_repr}");
      return Ok(());
    }
    let table = ensure_table(&mut doc, table_name)?;
    insert_table_item(table, &name, new_item);
    println!("Updated {name} in [{table_name}] = {new_repr}");
  } else {
    if args.dry_run {
      println!("[dry-run] add {name} to [{table_name}] = {new_repr}");
      return Ok(());
    }
    let table = ensure_table(&mut doc, table_name)?;
    insert_table_item(table, &name, new_item);
    println!("Added {name} to [{table_name}] = {new_repr}");
  }
  fs::write(&manifest_path, doc.to_string()).map_err(|e| format!("Failed to write Jekt.toml: {e}"))?;
  if args.no_verify {
    note_lock_untouched_for_no_verify(cwd);
  } else if let Some(package) = lock_package {
    upsert_locked_package(cwd, package);
  }
  Ok(())
}

pub(crate) fn run_pkg_remove(cwd: &Path, args: &PkgRemoveArgs) -> Result<(), String> {
  let (manifest_path, _raw, manifest, mut doc) = load_editable_manifest(cwd)?;
  if args.names.is_empty() {
    return Err("At least one package name is required".to_string());
  }
  let selected_tables: Vec<&str> = if args.dev {
    vec!["dev-dependencies"]
  } else if args.private {
    vec!["private-dependencies"]
  } else if args.workspace {
    vec!["workspace-dependencies"]
  } else {
    DEP_TABLES.to_vec()
  };

  for name in &args.names {
    let found = selected_tables
      .iter()
      .any(|table_name| doc.get(table_name).and_then(Item::as_table).and_then(|table| table.get(name)).is_some());
    if !found {
      if let Some((version, module)) = detect_qt_module(name)
        && manifest
          .qt
          .as_ref()
          .is_some_and(|qt| qt.version == version && qt.modules.iter().any(|item| item == &module))
      {
        return Err(format!(
          "'{name}' is configured in [qt].modules; edit [qt] in Jekt.toml manually"
        ));
      }
      return Err(format!("Dependency '{name}' not found in the selected dependency tables"));
    }
  }

  if args.dry_run {
    for table_name in &selected_tables {
      let Some(table) = doc.get(table_name).and_then(Item::as_table) else {
        continue;
      };
      let mut removed_any = false;
      for name in &args.names {
        if table.get(name).is_some() {
          println!("[dry-run] remove {name} from [{table_name}]");
          removed_any = true;
        }
      }
      if removed_any {
        let remaining = table.iter().filter(|(key, _)| !args.names.iter().any(|name| name.as_str() == *key)).count();
        if remaining == 0 {
          println!("[dry-run] prune empty table [{table_name}]");
        }
      }
    }
    return Ok(());
  }

  let mut changed = false;
  for table_name in &selected_tables {
    let (removed, empty) = {
      let Some(table) = doc.get_mut(table_name).and_then(Item::as_table_mut) else {
        continue;
      };
      let mut removed = Vec::new();
      for name in &args.names {
        if table.remove(name).is_some() {
          removed.push(name.clone());
        }
      }
      (removed, table.is_empty())
    };
    for name in removed {
      println!("Removed {name} from [{table_name}]");
      changed = true;
    }
    if empty {
      doc.remove(table_name);
      println!("Pruned empty table [{table_name}]");
    }
  }
  if changed {
    fs::write(&manifest_path, doc.to_string()).map_err(|e| format!("Failed to write Jekt.toml: {e}"))?;
    remove_locked_packages(cwd, &args.names);
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use std::sync::atomic::{AtomicUsize, Ordering};
  use std::time::{SystemTime, UNIX_EPOCH};

  use super::*;

  static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

  struct TempDir(PathBuf);
  impl TempDir {
    fn new(tag: &str) -> Self {
      let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
      let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
      let path = std::env::temp_dir().join(format!("jekt-pkg-edit-{tag}-{}-{id}-{nanos}", std::process::id()));
      fs::create_dir_all(&path).expect("create temp dir");
      Self(path)
    }
  }
  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  #[test]
  fn parse_pkg_spec_handles_name_and_requirement() {
    assert_eq!(parse_pkg_spec("zlib").expect("plain"), ("zlib".to_string(), None));
    assert_eq!(
      parse_pkg_spec("zlib@1.2.3").expect("version"),
      ("zlib".to_string(), Some("1.2.3".to_string()))
    );
    assert_eq!(
      parse_pkg_spec("zlib@>= 1.2").expect("constraint"),
      ("zlib".to_string(), Some(">= 1.2".to_string()))
    );
    assert_eq!(
      parse_pkg_spec("zlib@1.2@3").expect("multiple at"),
      ("zlib".to_string(), Some("1.2@3".to_string()))
    );
    assert!(parse_pkg_spec("@1.0").is_err());
    assert!(parse_pkg_spec("zlib@").is_err());
    assert!(parse_pkg_spec("bad name").is_err());
    assert!(parse_pkg_spec("").is_err());
  }

  #[test]
  fn choose_version_req_handles_semver_and_non_semver() {
    assert_eq!(choose_version_req("11.0.2"), (">= 11.0.2".to_string(), None));
    assert_eq!(choose_version_req("6.8"), (">= 6.8".to_string(), None));
    assert_eq!(choose_version_req("3.0p1"), (">= 3.0p1".to_string(), None));
    assert_eq!(choose_version_req("1.2.3-rc1"), (">= 1.2.3-rc1".to_string(), None));
    let (epoch, warning) = choose_version_req("1:1.2.3");
    assert!(epoch.is_empty());
    assert!(warning.expect("epoch warning").contains("1:1.2.3"));
    let (date, warning) = choose_version_req("20240501");
    assert!(date.is_empty());
    assert!(warning.expect("date warning").contains("20240501"));
    assert!(translate_version_req(Some("*")).iter().any(|clause| clause == "= *"));
    assert!(translate_version_req(Some("")).is_empty());
  }

  #[test]
  fn detect_qt_module_matches_only_module_names() {
    assert_eq!(detect_qt_module("Qt6Widgets"), Some(("6".to_string(), "Widgets".to_string())));
    assert_eq!(detect_qt_module("Qt5Core"), Some(("5".to_string(), "Core".to_string())));
    assert_eq!(detect_qt_module("qt5ct"), None);
    assert_eq!(detect_qt_module("qtermwidget"), None);
    assert_eq!(detect_qt_module("Qt4Core"), None);
    assert_eq!(detect_qt_module("Qt6"), None);
  }

  #[test]
  fn relative_path_between_handles_siblings_and_nesting() {
    assert_eq!(
      relative_path_between(Path::new("/work/app"), Path::new("/work/mylib")),
      "../mylib"
    );
    assert_eq!(
      relative_path_between(Path::new("/work/app"), Path::new("/work/libs/mylib")),
      "../libs/mylib"
    );
    assert_eq!(relative_path_between(Path::new("/work/app"), Path::new("/work/app")), ".");
  }

  #[test]
  fn toml_edit_preserves_comments_and_quotes_special_keys() {
    let tmp = TempDir::new("toml");
    let manifest = tmp.0.join("Jekt.toml");
    fs::write(
      &manifest,
      "[package]\nname = \"demo\"\n\n# keep this comment\n[dependencies]\n# existing comment\nzlib = \">= 1.0\"\n",
    )
    .expect("write manifest");
    let args = PkgAddArgs {
      spec: Some("gtk+-3.0@>= 3.0".to_string()),
      path: None,
      dev: false,
      private: false,
      optional: false,
      pkgconf: None,
      with_path: Vec::new(),
      no_verify: true,
      dry_run: false,
    };
    run_pkg_add(&tmp.0, &args).expect("add special key");
    let text = fs::read_to_string(&manifest).expect("read manifest");
    assert!(text.contains("# keep this comment"), "text:\n{text}");
    assert!(text.contains("# existing comment"), "text:\n{text}");
    assert!(text.contains("'gtk+-3.0'"), "text:\n{text}");
    let parsed: Manifest = toml::from_str(&text).expect("parse manifest");
    assert!(parsed.dependencies.as_ref().and_then(|deps| deps.get("gtk+-3.0")).is_some());

    let args2 = PkgAddArgs {
      spec: Some("libfoo.2@>= 2.0".to_string()),
      ..args.clone()
    };
    run_pkg_add(&tmp.0, &args2).expect("add dotted key");
    let text = fs::read_to_string(&manifest).expect("read manifest");
    assert!(text.contains("'libfoo.2'"), "text:\n{text}");

    let remove_args = PkgRemoveArgs {
      names: vec!["gtk+-3.0".to_string(), "zlib".to_string()],
      dev: false,
      private: false,
      workspace: false,
      dry_run: false,
    };
    run_pkg_remove(&tmp.0, &remove_args).expect("remove dependencies");
    let text = fs::read_to_string(&manifest).expect("read manifest");
    assert!(!text.contains("gtk+-3.0"), "text:\n{text}");
    assert!(!text.contains("zlib"), "text:\n{text}");
    assert!(text.contains("# keep this comment"), "text:\n{text}");
    assert!(text.contains("libfoo.2"), "text:\n{text}");
    let parsed: Manifest = toml::from_str(&text).expect("parse manifest");
    assert!(parsed.dependencies.as_ref().and_then(|deps| deps.get("libfoo.2")).is_some());
  }

  #[test]
  fn toml_edit_updates_duplicate_and_prunes_empty_table() {
    let tmp = TempDir::new("dup");
    fs::write(
      tmp.0.join("Jekt.toml"),
      "[package]\nname = \"demo\"\n\n[dependencies]\nfoo = \">= 1.0\"\n",
    )
    .expect("write manifest");
    let update = PkgAddArgs {
      spec: Some("foo@>= 2.0".to_string()),
      path: None,
      dev: false,
      private: false,
      optional: false,
      pkgconf: None,
      with_path: Vec::new(),
      no_verify: true,
      dry_run: false,
    };
    run_pkg_add(&tmp.0, &update).expect("update duplicate");
    let text = fs::read_to_string(tmp.0.join("Jekt.toml")).expect("read manifest");
    assert!(text.contains("foo = \">= 2.0\""), "text:\n{text}");
    let update_same = PkgAddArgs {
      spec: Some("foo@>= 2.0".to_string()),
      ..update.clone()
    };
    run_pkg_add(&tmp.0, &update_same).expect("already up to date");
    let remove = PkgRemoveArgs {
      names: vec!["foo".to_string()],
      dev: false,
      private: false,
      workspace: false,
      dry_run: false,
    };
    run_pkg_remove(&tmp.0, &remove).expect("remove foo");
    let text = fs::read_to_string(tmp.0.join("Jekt.toml")).expect("read manifest");
    assert!(!text.contains("[dependencies]"), "text:\n{text}");
  }
}
