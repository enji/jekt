mod clean;
mod cli;
mod install;
mod lockfile;
mod manifest;
mod ninja;
mod pkg_edit;
mod pkgconf;
mod scaffold;
mod scanner;

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

use clap::Parser;

use crate::cli::{Cli, Commands, ResolvedBuildConfig};
use crate::manifest::{load_manifest, read_manifest_excludes};
use crate::ninja::{generate_project, sync_compile_commands};
use crate::scaffold::{scaffold_init_project, scaffold_new_project};
use crate::scanner::{
  compute_state_fingerprint, resolve_bin_targets, resolve_example_targets, resolve_test_targets, scan_project_files,
};

fn format_missing_example_error(wanted: &str, available: &[(String, PathBuf)]) -> String {
  if available.is_empty() {
    format!("Example target '{wanted}' not found (no examples found under examples/)")
  } else {
    let names: Vec<&str> = available.iter().map(|(n, _)| n.as_str()).collect();
    format!(
      "Example target '{wanted}' not found. Available examples: {}",
      names.join(", ")
    )
  }
}

fn main() {
  if let Err(err) = run() {
    eprintln!("error: {err}");
    std::process::exit(1);
  }
}

fn run() -> Result<(), String> {
  let cli = Cli::parse();

  if let Commands::Clean(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    return crate::clean::clean_project(&root_dir, args);
  }
  if let Commands::Uninstall(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    return crate::install::uninstall_project(&root_dir, args);
  }
  if let Commands::PkgList(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    let bin = crate::pkgconf::resolve_pkgconf_bin(args.pkgconf.as_deref(), &root_dir);
    let items = crate::pkgconf::list_packages(&bin, &args.with_path)?;
    let formatted = crate::pkgconf::format_pkg_list(&items, args.names_only);
    if !formatted.is_empty() {
      println!("{formatted}");
    }
    return Ok(());
  }
  if let Commands::PkgSearch(args) = &cli.command {
    if args.query.trim().is_empty() {
      return Err("Package search query cannot be empty".to_string());
    }
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    let bin = crate::pkgconf::resolve_pkgconf_bin(args.pkgconf.as_deref(), &root_dir);
    let items = crate::pkgconf::list_packages(&bin, &args.with_path)?;
    let filtered: Vec<crate::pkgconf::PkgSummary> =
      crate::pkgconf::filter_packages(&items, &args.query).into_iter().cloned().collect();
    if filtered.is_empty() {
      eprintln!("No packages matching '{}'", args.query);
      return Ok(());
    }
    let formatted = crate::pkgconf::format_pkg_list(&filtered, args.names_only);
    if !formatted.is_empty() {
      println!("{formatted}");
    }
    return Ok(());
  }
  if let Commands::PkgInfo(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    let bin = crate::pkgconf::resolve_pkgconf_bin(args.pkgconf.as_deref(), &root_dir);
    let info = crate::pkgconf::query_pkg_info(&bin, &args.with_path, &args.name, args.is_static)?;
    println!("{}", crate::pkgconf::format_pkg_info(&info));
    return Ok(());
  }
  if let Commands::PkgAdd(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    return crate::pkg_edit::run_pkg_add(&root_dir, args);
  }
  if let Commands::PkgRemove(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    return crate::pkg_edit::run_pkg_remove(&root_dir, args);
  }

  let (common_opts, mode, install_args) = match &cli.command {
    Commands::New(new_args) => return scaffold_new_project(new_args),
    Commands::Init(init_args) => return scaffold_init_project(init_args),
    Commands::Build(b) => (&b.common, "build", None),
    Commands::Run(r) => (&r.common, "run", None),
    Commands::Test(t) => (&t.common, "test", None),
    Commands::Generate(g) => (&g.common, "generate", None),
    Commands::Install(i) => (&i.common, "install", Some(i)),
    Commands::Clean(_) => unreachable!(),
    Commands::Uninstall(_) => unreachable!(),
    Commands::PkgList(_) | Commands::PkgSearch(_) | Commands::PkgInfo(_) => unreachable!(),
    Commands::PkgAdd(_) | Commands::PkgRemove(_) => unreachable!(),
  };

  let cfg = if mode == "install" {
    ResolvedBuildConfig::from_opts_with_default_profile(common_opts, "release")
  } else {
    ResolvedBuildConfig::from(common_opts)
  };
  let root_dir = env::current_dir().map_err(|e| e.to_string())?;

  if let Some(args) = install_args
    && args.dry_run
  {
    return crate::install::install_project(&root_dir, &cfg, args);
  }

  if mode != "install" {
    let (locked, update_lock) = match &cli.command {
      Commands::Build(b) => (b.lock.locked, b.lock.update_lock),
      Commands::Run(r) => (r.lock.locked, r.lock.update_lock),
      Commands::Test(t) => (t.lock.locked, t.lock.update_lock),
      Commands::Generate(g) => (g.lock.locked, g.lock.update_lock),
      _ => (false, false),
    };
    let lock_mode = crate::lockfile::LockMode::from_flags(locked, update_lock)?;
    let manifest = load_manifest(&root_dir)?;
    crate::lockfile::sync_lockfile(&root_dir, &manifest, &cfg, lock_mode)?;
  }

  let target_dir = root_dir.join("target").join(&cfg.profile);
  let ninja_path = target_dir.join("build.ninja");
  let compdb_path = target_dir.join("compile_commands.json");
  let root_compdb_link = root_dir.join("compile_commands.json");
  let state_path = target_dir.join(".build_state");

  // 1. Check fingerprint for file additions, deletions, or Jekt.toml updates
  let mut visited = HashSet::new();
  let current_fp = compute_state_fingerprint(&root_dir, &cfg, &mut visited)?;
  let prev_fp = fs::read_to_string(&state_path).unwrap_or_default();

  let need_regen = cfg.force_regen || !ninja_path.exists() || prev_fp.trim() != current_fp;

  let mut shared_pc_dirs = Vec::new();
  let generated = if need_regen {
    let mut workspace_stack = Vec::new();
    let mut workspace_cache = BTreeMap::new();
    let mut included_subninjas = HashSet::new();
    let res = generate_project(
      &root_dir,
      &cfg,
      &mut shared_pc_dirs,
      true,
      &mut workspace_stack,
      &mut workspace_cache,
      &mut included_subninjas,
    )?;
    fs::write(&state_path, format!("{current_fp}\n")).map_err(|e| e.to_string())?;
    Some(res)
  } else {
    None
  };

  // 2. Refresh compile_commands.json and keep project-root symlink synced to active profile
  if need_regen || !compdb_path.exists() || fs::symlink_metadata(&root_compdb_link).is_err() {
    sync_compile_commands(&root_dir, &target_dir, &ninja_path, &cfg.profile)?;
  }

  if mode == "generate" {
    return Ok(());
  }

  // 3. Invoke Ninja
  let mut ninja_cmd = Command::new("ninja");
  ninja_cmd.arg("-f").arg(&ninja_path);
  let excludes = read_manifest_excludes(&root_dir);

  if mode == "test" {
    let test_targets: Vec<PathBuf> = if let Some(project) = &generated {
      project.test_outputs.clone()
    } else {
      let manifest = load_manifest(&root_dir)?;
      let files = scan_project_files(&root_dir, &excludes);
      resolve_test_targets(&root_dir, &target_dir, &manifest, &files)
        .into_values()
        .map(|(_, out)| out)
        .collect()
    };
    if test_targets.is_empty() {
      println!("No test files found (place test sources under tests/)");
      return Ok(());
    }
    ninja_cmd.args(&test_targets);
    let status = ninja_cmd.status().map_err(|e| format!("Failed to run ninja: {e}"))?;
    if !status.success() {
      return Err("Test build failed".to_string());
    }
    for bin in test_targets {
      println!("Running test: {}", bin.display());
      let t_status = Command::new(&bin).status().map_err(|e| format!("Failed to run test ({}): {e}", bin.display()))?;
      if !t_status.success() {
        return Err(format!("Test failed: {}", bin.display()));
      }
    }
  } else if mode == "build" {
    let build_args = match &cli.command {
      Commands::Build(b) => b,
      _ => unreachable!(),
    };

    if build_args.example.is_some() || build_args.examples {
      let examples: Vec<(String, PathBuf)> = if let Some(project) = &generated {
        project.example_outputs.clone()
      } else {
        let manifest = load_manifest(&root_dir)?;
        resolve_example_targets(&root_dir, &target_dir, &manifest, &excludes)
          .into_iter()
          .map(|(name, (_, out))| (name, out))
          .collect()
      };

      if let Some(ref wanted) = build_args.example {
        let target_ex = examples
          .iter()
          .find(|(name, _)| name == wanted)
          .map(|(_, path)| path)
          .ok_or_else(|| format_missing_example_error(wanted, &examples))?;
        ninja_cmd.arg(target_ex);
      } else if build_args.examples {
        if examples.is_empty() {
          println!("No example files found (place example sources under examples/)");
          return Ok(());
        }
        for (_, path) in &examples {
          ninja_cmd.arg(path);
        }
      }
    }

    let status = ninja_cmd.status().map_err(|e| format!("Failed to run ninja: {e}"))?;
    if !status.success() {
      return Err("Build failed".to_string());
    }
  } else if mode == "install" {
    let Some(install_args) = install_args else {
      return Err("Missing install arguments".to_string());
    };
    if let Some(ref wanted_bin) = install_args.bin {
      let bin_path = if let Some(project) = &generated {
        project.bin_outputs.iter().find(|(name, _)| name == wanted_bin).map(|(_, path)| path.clone())
      } else {
        let manifest = load_manifest(&root_dir)?;
        let files = scan_project_files(&root_dir, &excludes);
        resolve_bin_targets(&root_dir, &manifest, &files)
          .into_iter()
          .find(|bin| &bin.name == wanted_bin)
          .map(|bin| target_dir.join(&bin.name))
      };
      let Some(bin_path) = bin_path else {
        return Err(format!("Binary target '{wanted_bin}' not found"));
      };
      ninja_cmd.arg(bin_path);
    }
    let status = ninja_cmd.status().map_err(|e| format!("Failed to run ninja: {e}"))?;
    if !status.success() {
      return Err("Build failed".to_string());
    }
    return crate::install::install_project(&root_dir, &cfg, install_args);
  } else {
    // mode == "run"
    let run_args = match &cli.command {
      Commands::Run(r) => r,
      _ => unreachable!(),
    };

    let target_bin: PathBuf = if let Some(ref wanted_example) = run_args.example {
      let examples: Vec<(String, PathBuf)> = if let Some(project) = &generated {
        project.example_outputs.clone()
      } else {
        let manifest = load_manifest(&root_dir)?;
        resolve_example_targets(&root_dir, &target_dir, &manifest, &excludes)
          .into_iter()
          .map(|(name, (_, out))| (name, out))
          .collect()
      };

      examples
        .iter()
        .find(|(name, _)| name == wanted_example)
        .map(|(_, path)| path.clone())
        .ok_or_else(|| format_missing_example_error(wanted_example, &examples))?
    } else {
      let (bins, default_run): (Vec<(String, PathBuf)>, Option<String>) = if let Some(project) = &generated {
        (project.bin_outputs.clone(), project.default_bin_name.clone())
      } else {
        let manifest = load_manifest(&root_dir)?;
        let files = scan_project_files(&root_dir, &excludes);
        let bin_list: Vec<(String, PathBuf)> = resolve_bin_targets(&root_dir, &manifest, &files)
          .into_iter()
          .map(|b| {
            let path = target_dir.join(&b.name);
            (b.name, path)
          })
          .collect();
        (bin_list, manifest.package.default_run.clone())
      };

      let wanted = run_args.bin.as_ref().or(default_run.as_ref());
      if let Some(target_name) = wanted {
        bins
          .iter()
          .find(|(name, _)| name == target_name)
          .map(|(_, path)| path.clone())
          .ok_or_else(|| format!("Binary target '{target_name}' not found"))?
      } else {
        bins
          .first()
          .map(|(_, path)| path.clone())
          .ok_or_else(|| "No executable binary target found".to_string())?
      }
    };

    ninja_cmd.arg(&target_bin);
    let status = ninja_cmd.status().map_err(|e| format!("Failed to run ninja: {e}"))?;
    if !status.success() {
      return Err("Build failed".to_string());
    }

    let r_status = Command::new(&target_bin)
      .args(&run_args.args)
      .status()
      .map_err(|e| format!("Failed to execute binary: {e}"))?;
    if !r_status.success() {
      return Err(format!("Process exited with non-zero status: {r_status}"));
    }
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use std::path::Path;

  use super::*;
  use crate::clean::*;
  use crate::cli::*;
  use crate::install::*;
  use crate::manifest::*;
  use crate::ninja::*;
  use crate::pkgconf::*;
  use crate::scanner::*;

  struct TempDir(PathBuf);

  impl TempDir {
    fn new(tag: &str) -> Self {
      let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before epoch")
        .as_nanos();
      let pid = std::process::id();
      let path = env::temp_dir().join(format!("jekt-test-{tag}-{pid}-{nanos}"));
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

  fn minimal_manifest(extra: &str) -> String {
    format!("[package]\nname = \"demo\"\nversion = \"0.1.0\"\nstd = \"c++23\"\nc-std = \"c17\"\n\n{extra}")
  }

  fn test_cfg(profile: &str) -> ResolvedBuildConfig {
    ResolvedBuildConfig {
      profile: profile.to_string(),
      features: Vec::new(),
      no_default_features: false,
      force_regen: false,
      pkgconf_bin: "pkgconf".to_string(),
      cli_cc: None,
      cli_cxx: None,
    }
  }

  fn generate_with_cfg(root: &Path, cfg: &ResolvedBuildConfig) -> Result<GeneratedProject, String> {
    let mut shared_pc_dirs = Vec::new();
    let mut workspace_stack = Vec::new();
    let mut workspace_cache = BTreeMap::new();
    let mut included_subninjas = HashSet::new();
    generate_project(
      root,
      cfg,
      &mut shared_pc_dirs,
      true,
      &mut workspace_stack,
      &mut workspace_cache,
      &mut included_subninjas,
    )
  }

  #[test]
  fn lto_flag_selection_matches_compiler_family() {
    assert_eq!(LtoSetting::Bool(false).as_flag(true), None);
    assert_eq!(LtoSetting::Bool(false).as_flag(false), None);
    assert_eq!(LtoSetting::Bool(true).as_flag(false).as_deref(), Some("-flto"));
    assert_eq!(LtoSetting::Mode("off".to_string()).as_flag(false), None);
    assert_eq!(LtoSetting::Mode("false".to_string()).as_flag(true), None);
    assert_eq!(
      LtoSetting::Mode("thin".to_string()).as_flag(true).as_deref(),
      Some("-flto=thin")
    );
    assert_eq!(LtoSetting::Mode("thin".to_string()).as_flag(false).as_deref(), Some("-flto"));
    assert_eq!(
      LtoSetting::Mode("auto".to_string()).as_flag(false).as_deref(),
      Some("-flto=auto")
    );
    assert_eq!(LtoSetting::Mode("auto".to_string()).as_flag(true).as_deref(), Some("-flto"));
    assert_eq!(LtoSetting::Mode("full".to_string()).as_flag(false).as_deref(), Some("-flto"));
  }

  #[test]
  fn gcc_thin_warning_child() {
    let Some(root) = env::var_os("JEKT_TEST_GCC_THIN_ROOT") else {
      return;
    };
    generate_with_cfg(&PathBuf::from(root), &test_cfg("release")).expect("generate thin LTO test project");
  }

  #[test]
  fn gcc_thin_falls_back_and_warns() {
    let tmp = TempDir::new("thin-warning");
    let manifest = minimal_manifest(
      "[profile.release]\nlto = \"thin\"\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\n",
    );
    write_file(&tmp.path().join("Jekt.toml"), &manifest);

    let exe = env::current_exe().expect("current test executable");
    let output = Command::new(exe)
      .args(["--exact", "--nocapture", "tests::gcc_thin_warning_child"])
      .env("JEKT_TEST_GCC_THIN_ROOT", tmp.path())
      .output()
      .expect("run child test");
    assert!(
      output.status.success(),
      "child test failed: {}",
      String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
      stderr.contains("warning: lto = \"thin\" is not supported by GCC; falling back to -flto"),
      "expected thin LTO warning, got: {stderr}"
    );
    let ninja = fs::read_to_string(tmp.path().join("target/release/build.ninja")).expect("read build.ninja");
    assert!(ninja.contains("-flto"));
    assert!(!ninja.contains("-flto=thin"));
  }

  #[test]
  fn ar_selection_priority_after_profile_resolution() {
    let explicit = TempDir::new("ar-explicit");
    write_file(
      &explicit.path().join("Jekt.toml"),
      &minimal_manifest(
        "[profile.release]\nlto = true\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\nar = \"custom-ar\"\n",
      ),
    );
    let explicit_project = generate_with_cfg(explicit.path(), &test_cfg("release")).expect("generate explicit ar");
    let explicit_ninja = fs::read_to_string(explicit_project.ninja_path).expect("read explicit ar ninja");
    assert!(explicit_ninja.contains("\nar = custom-ar\n"));

    let lto = TempDir::new("ar-lto");
    write_file(
      &lto.path().join("Jekt.toml"),
      &minimal_manifest("[profile.release]\nlto = true\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\n"),
    );
    let lto_project = generate_with_cfg(lto.path(), &test_cfg("release")).expect("generate LTO ar");
    let lto_ninja = fs::read_to_string(lto_project.ninja_path).expect("read LTO ar ninja");
    let expected_lto_ar = if find_in_path("gcc-ar").is_some() {
      "gcc-ar"
    } else if find_in_path("llvm-ar").is_some() {
      "llvm-ar"
    } else {
      "ar"
    };
    assert!(lto_ninja.contains(&format!("\nar = {expected_lto_ar}\n")));

    let no_lto = TempDir::new("ar-no-lto");
    write_file(
      &no_lto.path().join("Jekt.toml"),
      &minimal_manifest(
        "[profile.release]\nlto = false\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\n",
      ),
    );
    let no_lto_project = generate_with_cfg(no_lto.path(), &test_cfg("release")).expect("generate non-LTO ar");
    let no_lto_ninja = fs::read_to_string(no_lto_project.ninja_path).expect("read non-LTO ar ninja");
    assert!(no_lto_ninja.contains("\nar = ar\n"));
  }

  #[test]
  fn quote_ninja_shell_arg_preserves_spaces_and_escapes_specials() {
    assert_eq!(quote_ninja_shell_arg("plain"), "'plain'");
    assert_eq!(quote_ninja_shell_arg("two words"), "'two words'");
    assert_eq!(quote_ninja_shell_arg("a'b"), "'a'\\''b'");
    assert_eq!(quote_ninja_shell_arg("$HOME"), "'$$HOME'");
    assert_eq!(quote_ninja_shell_arg("x y$z'q"), "'x y$$z'\\''q'");
  }

  #[test]
  fn regenerate_ninja_quotes_forwarded_arguments() {
    let tmp = TempDir::new("regen-quote");
    write_file(&tmp.path().join("Jekt.toml"), &minimal_manifest(""));
    let cfg = ResolvedBuildConfig {
      profile: "dev".to_string(),
      features: vec!["feat one".to_string(), "two".to_string()],
      no_default_features: true,
      force_regen: false,
      pkgconf_bin: "pkg$conf".to_string(),
      cli_cc: Some("cc path$1".to_string()),
      cli_cxx: Some("cxx'tool".to_string()),
    };
    let project = generate_with_cfg(tmp.path(), &cfg).expect("generate regen test project");
    let ninja = fs::read_to_string(project.ninja_path).expect("read regen build.ninja");
    let expected = "command = $self_exe generate --profile 'dev' --force --pkgconf 'pkg$$conf' --features 'feat one,two' --no-default-features --cc 'cc path$$1' --cxx 'cxx'\\''tool'";
    assert!(ninja.contains(expected), "missing quoted regen command in:\n{ninja}");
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

  fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
  }

  fn write_file_with_mode(path: &Path, contents: &str, mode: u32) {
    write_file(path, contents);
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set permissions");
    }
    #[cfg(not(unix))]
    {
      let _ = mode;
    }
  }

  #[test]
  fn is_executable_file_checks_file_type_and_permissions() {
    let tmp = TempDir::new("executable-file");
    let executable = tmp.path().join("run.sh");
    let plain = tmp.path().join("plain.txt");
    let directory = tmp.path().join("subdir");
    write_file_with_mode(&executable, "#!/bin/sh\n", 0o755);
    write_file_with_mode(&plain, "data\n", 0o644);
    fs::create_dir_all(&directory).expect("create directory");

    assert!(is_executable_file(&executable));
    assert!(!is_executable_file(&plain));
    assert!(!is_executable_file(&directory));
    assert!(!is_executable_file(&tmp.path().join("missing")));
  }

  #[test]
  fn find_in_path_handles_slash_paths_without_mutating_path() {
    let tmp = TempDir::new("find-in-path");
    let executable = tmp.path().join("tool-exe");
    let plain = tmp.path().join("tool-plain");
    write_file_with_mode(&executable, "#!/bin/sh\n", 0o755);
    write_file_with_mode(&plain, "data\n", 0o644);
    let executable_arg = executable.to_string_lossy().into_owned();
    let plain_arg = plain.to_string_lossy().into_owned();
    let missing_arg = tmp.path().join("missing").to_string_lossy().into_owned();

    assert_eq!(find_in_path(&executable_arg), Some(executable));
    assert_eq!(find_in_path(&plain_arg), None);
    assert_eq!(find_in_path(&missing_arg), None);
  }

  #[test]
  fn split_shell_flags_handles_quotes_escapes_and_errors() {
    assert_eq!(
      split_shell_flags(r#"-I"/a b" foo'bar baz'"#).expect("tokenize"),
      strings(&["-I/a b", "foobar baz"])
    );
    assert_eq!(
      split_shell_flags(r#"foo\ bar baz"#).expect("tokenize"),
      strings(&["foo bar", "baz"])
    );
    assert_eq!(split_shell_flags("\"\" '' ").expect("tokenize"), strings(&["", ""]));
    assert_eq!(split_shell_flags("a\"\"b").expect("tokenize"), strings(&["ab"]));
    assert_eq!(split_shell_flags(r#""a\"b""#).expect("tokenize"), strings(&["a\"b"]));
    assert_eq!(split_shell_flags(r#""a\\b""#).expect("tokenize"), strings(&["a\\b"]));
    assert_eq!(split_shell_flags(r#""a\$b""#).expect("tokenize"), strings(&["a$b"]));
    assert_eq!(split_shell_flags(r#""a\`b""#).expect("tokenize"), strings(&["a`b"]));
    assert_eq!(split_shell_flags(r#""a\xb""#).expect("tokenize"), strings(&["a\\xb"]));
    assert_eq!(
      split_shell_flags("héllo 世界 \"ç a\"").expect("tokenize"),
      strings(&["héllo", "世界", "ç a"])
    );
    assert!(split_shell_flags("   ").expect("tokenize").is_empty());

    let single = split_shell_flags("'unterminated").expect_err("unclosed single quote");
    assert!(single.contains("single quote"), "unexpected error: {single}");
    let double = split_shell_flags(r#""unterminated"#).expect_err("unclosed double quote");
    assert!(double.contains("double quote"), "unexpected error: {double}");
    let trailing = split_shell_flags(r#"foo\"#).expect_err("trailing backslash");
    assert!(trailing.contains("backslash"), "unexpected error: {trailing}");
    let trailing_double = split_shell_flags(r#""foo\"#).expect_err("trailing double-quoted backslash");
    assert!(trailing_double.contains("backslash"), "unexpected error: {trailing_double}");
  }

  #[test]
  fn format_ninja_shell_flags_quotes_only_when_needed() {
    let flags = strings(&["-O3", "-Wall", "-I/usr/include", "-I/a b", "-Wl,-rpath,$ORIGIN", "a'b", ""]);
    assert_eq!(
      format_ninja_shell_flags(&flags),
      "-O3 -Wall -I/usr/include '-I/a b' '-Wl,-rpath,$$ORIGIN' 'a'\\''b' ''"
    );
    for token in [
      "a\"b", "a\\b", "a$b", "a`b", "a;b", "a&b", "a|b", "a<b", "a>b", "a(b", "a)b", "a*b", "a?b", "a#b", "a~b", "a!b",
    ] {
      let formatted = format_ninja_shell_flags(&[token.to_string()]);
      assert!(
        formatted.starts_with('\'') && formatted.ends_with('\''),
        "token {token:?} was not quoted: {formatted}"
      );
    }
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

  #[test]
  fn install_prefix_resolution_handles_explicit_home_and_missing_home() {
    let cwd = Path::new("/work/project");
    assert_eq!(
      resolve_install_prefix(Some(Path::new("/opt/app")), None, cwd).expect("absolute prefix"),
      PathBuf::from("/opt/app")
    );
    assert_eq!(
      resolve_install_prefix(Some(Path::new("rel/prefix")), None, cwd).expect("relative prefix"),
      cwd.join("rel/prefix")
    );
    assert_eq!(
      resolve_install_prefix(None, Some(std::ffi::OsStr::new("/home/alice")), cwd).expect("home prefix"),
      PathBuf::from("/home/alice").join(".jekt")
    );
    assert!(resolve_install_prefix(None, None, cwd).is_err());
    assert!(resolve_install_prefix(None, Some(std::ffi::OsStr::new("")), cwd).is_err());
  }

  #[test]
  fn join_destdir_strips_prefix_root_and_handles_trailing_slashes() {
    assert_eq!(
      join_destdir(Some(Path::new("/tmp/stage")), Path::new("/usr/local")),
      PathBuf::from("/tmp/stage/usr/local")
    );
    assert_eq!(
      join_destdir(Some(Path::new("/tmp/stage/")), Path::new("/usr/local/")),
      PathBuf::from("/tmp/stage/usr/local")
    );
    assert_eq!(join_destdir(None, Path::new("/usr/local")), PathBuf::from("/usr/local"));
    assert_eq!(
      join_destdir(Some(Path::new("/tmp/stage")), Path::new("opt/app")),
      PathBuf::from("/tmp/stage/opt/app")
    );
    assert_eq!(
      resolve_destdir(Some(Path::new("/cli")), Some(std::ffi::OsStr::new("/env"))),
      Some(PathBuf::from("/cli"))
    );
    assert_eq!(
      resolve_destdir(None, Some(std::ffi::OsStr::new("/env"))),
      Some(PathBuf::from("/env"))
    );
    assert_eq!(resolve_destdir(None, Some(std::ffi::OsStr::new(""))), None);
    assert_eq!(resolve_destdir(None, None), None);
  }

  #[test]
  fn is_dir_in_path_handles_presence_trailing_slash_and_empty_entries() {
    let tmp = TempDir::new("install-path");
    let bin = tmp.path().join("bin");
    fs::create_dir_all(&bin).expect("create bin dir");
    let present = format!("{}:/nonexistent", bin.display());
    assert!(is_dir_in_path(&bin, Some(std::ffi::OsStr::new(present.as_str()))));
    let trailing = format!("{}/", bin.display());
    assert!(is_dir_in_path(&bin, Some(std::ffi::OsStr::new(trailing.as_str()))));
    assert!(!is_dir_in_path(&bin, Some(std::ffi::OsStr::new("/nonexistent"))));
    assert!(!is_dir_in_path(Path::new("."), Some(std::ffi::OsStr::new(""))));
    assert!(!is_dir_in_path(&bin, Some(std::ffi::OsStr::new(":"))));
    assert!(!is_dir_in_path(&bin, None));
  }

  #[test]
  fn clean_profile_validation_rejects_unsafe_names() {
    assert!(validate_profile_name("dev").is_ok());
    assert!(validate_profile_name("release").is_ok());
    assert!(validate_profile_name("custom-1").is_ok());
    assert!(validate_profile_name("../foo").is_err());
    assert!(validate_profile_name("a/b").is_err());
    assert!(validate_profile_name("..").is_err());
    assert!(validate_profile_name("").is_err());
    assert!(validate_profile_name(".").is_err());
  }

  #[test]
  fn clean_symlink_target_matching_handles_relative_and_absolute_targets() {
    let link = Path::new("/proj/compile_commands.json");
    let dev = Path::new("/proj/target/dev");
    assert!(symlink_points_into_dir(
      link,
      Path::new("target/dev/compile_commands.json"),
      dev
    ));
    assert!(symlink_points_into_dir(
      link,
      Path::new("/proj/target/dev/compile_commands.json"),
      dev
    ));
    assert!(symlink_points_into_dir(
      link,
      Path::new("./target/dev/compile_commands.json"),
      dev
    ));
    assert!(!symlink_points_into_dir(
      link,
      Path::new("target/release/compile_commands.json"),
      dev
    ));
    assert!(!symlink_points_into_dir(
      link,
      Path::new("../outside/compile_commands.json"),
      dev
    ));
    assert!(!symlink_points_into_dir(
      link,
      Path::new("target/dev/../release/compile_commands.json"),
      dev
    ));
    assert!(symlink_points_into_dir(
      link,
      Path::new("target/release/compile_commands.json"),
      Path::new("/proj/target")
    ));
  }

  #[test]
  fn pkg_parse_list_all_deduplicates_and_sorts() {
    let items = parse_list_all("zeta Zeta package\n\nbeta  Beta first\nalpha\nbeta Beta second\nalpha Alpha later\n");
    assert_eq!(
      items,
      vec![
        PkgSummary {
          name: "alpha".to_string(),
          description: "Alpha later".to_string()
        },
        PkgSummary {
          name: "beta".to_string(),
          description: "Beta first".to_string()
        },
        PkgSummary {
          name: "zeta".to_string(),
          description: "Zeta package".to_string()
        },
      ]
    );
  }

  #[test]
  fn pkg_filter_packages_matches_name_and_description() {
    let items = parse_list_all("alpha Alpha compression\nbeta Beta network\n");
    let by_name: Vec<&str> = filter_packages(&items, "ALPHA").iter().map(|item| item.name.as_str()).collect();
    assert_eq!(by_name, vec!["alpha"]);
    let by_desc: Vec<&str> = filter_packages(&items, "NETWORK").iter().map(|item| item.name.as_str()).collect();
    assert_eq!(by_desc, vec!["beta"]);
    assert!(filter_packages(&items, "missing").is_empty());
  }

  #[test]
  fn pkg_parse_requires_list_keeps_constraints() {
    assert_eq!(
      parse_requires_list("zlib >= 1.2\n\n foo = 2 \nbar < 3\r\n"),
      vec!["zlib >= 1.2", "foo = 2", "bar < 3"]
    );
  }

  #[test]
  fn pkg_format_info_and_list() {
    let info = PkgInfo {
      name: "demo".to_string(),
      version: "1.2.3".to_string(),
      description: "Demo package".to_string(),
      pc_path: Some("/tmp/demo.pc".to_string()),
      cflags: "-I/inc".to_string(),
      libs: "-L/lib -ldemo".to_string(),
      requires: vec!["zlib >= 1.2".to_string()],
      requires_private: Vec::new(),
    };
    assert_eq!(
      format_pkg_info(&info),
      "Name: demo\nVersion: 1.2.3\nDescription: Demo package\nPath: /tmp/demo.pc\nCflags: -I/inc\nLibs: -L/lib -ldemo\nRequires: zlib >= 1.2\nRequires.private: (none)"
    );
    let empty = PkgInfo {
      name: "empty".to_string(),
      version: "1.0".to_string(),
      description: String::new(),
      pc_path: None,
      cflags: String::new(),
      libs: String::new(),
      requires: Vec::new(),
      requires_private: Vec::new(),
    };
    assert_eq!(
      format_pkg_info(&empty),
      "Name: empty\nVersion: 1.0\nCflags: (none)\nLibs: (none)\nRequires: (none)\nRequires.private: (none)"
    );
    let list = vec![
      PkgSummary {
        name: "a".to_string(),
        description: "short".to_string(),
      },
      PkgSummary {
        name: "long".to_string(),
        description: "Long".to_string(),
      },
      PkgSummary {
        name: "bare".to_string(),
        description: String::new(),
      },
    ];
    assert_eq!(format_pkg_list(&list, false), "a     short\nlong  Long\nbare");
    assert_eq!(format_pkg_list(&list, true), "a\nlong\nbare");
  }

  #[test]
  fn effective_export_pc_truth_table_and_lib_defaults() {
    let default_lib = LibConfig::default();
    assert_eq!(default_lib.kind, "static");
    assert!(default_lib.export_pc);
    assert!(!effective_export_pc(false, None));
    assert!(!effective_export_pc(false, Some(&default_lib)));
    assert!(effective_export_pc(true, None));
    assert!(effective_export_pc(true, Some(&default_lib)));
    let disabled = LibConfig {
      name: None,
      kind: "static".to_string(),
      export_pc: false,
    };
    assert!(!effective_export_pc(true, Some(&disabled)));
    let enabled = LibConfig {
      name: None,
      kind: "static".to_string(),
      export_pc: true,
    };
    assert!(effective_export_pc(true, Some(&enabled)));
  }
}
