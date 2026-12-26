use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use crate::cli::ResolvedBuildConfig;
use crate::manifest::{DepSpec, LtoSetting, Manifest, OptLevel, ProfileConfig, QtConfig, effective_export_pc, parse_dep_map};
use crate::pkgconf::{PkgConfResolver, find_in_path, resolve_qt_toolchain, write_pc_file};
use crate::scanner::{
  is_c_file, is_cpp_file, resolve_bin_targets, resolve_example_targets, resolve_test_targets, scan_project_files,
};

pub(crate) fn compile_rule_for(path: &Path) -> &'static str {
  if is_c_file(path) { "c_compile" } else { "cxx_compile" }
}

pub(crate) fn link_rule_for(uses_cxx: bool) -> &'static str {
  if uses_cxx { "link_cxx" } else { "link_c" }
}

pub(crate) fn normalize_path_text(raw: &str) -> String {
  let stripped = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
    format!("//{rest}")
  } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
    rest.to_string()
  } else {
    raw.to_string()
  };
  stripped.replace('\\', "/")
}

pub(crate) fn normalize_path(path: &Path) -> String {
  normalize_path_text(&path.display().to_string())
}

pub(crate) fn escape_ninja(s: &str) -> String {
  normalize_path_text(s).replace('$', "$$").replace(':', "$:").replace(' ', "$ ")
}

pub(crate) fn archive_static_command() -> &'static str {
  // Windows Ninja invokes rules directly without a shell, so `rm -f ... && ...` chaining
  // silently skips the archive step. `ar rcs` creates or updates the archive in place.
  if cfg!(windows) { "$ar rcs $out $in" } else { "rm -f $out && $ar rcs $out $in" }
}

pub(crate) fn quote_ninja_shell_arg(value: &str) -> String {
  #[cfg(windows)]
  {
    quote_windows_arg(value)
  }
  #[cfg(not(windows))]
  {
    let shell_quoted = format!("'{}'", value.replace('\'', "'\\''"));
    shell_quoted.replace('$', "$$")
  }
}

// Windows Ninja invokes rule commands directly via CreateProcess without a POSIX shell, so
// arguments follow CommandLineToArgvW / MSVCRT double-quoting rules. Single quotes are
// ordinary characters. `$` is escaped as `$$` for Ninja's own expansion.
#[cfg(any(windows, test))]
fn quote_windows_arg(value: &str) -> String {
  let mut out = String::with_capacity(value.len() + 2);
  out.push('"');
  let mut backslashes = 0usize;
  for ch in value.chars() {
    if ch == '\\' {
      backslashes += 1;
      continue;
    }
    if ch == '"' {
      for _ in 0..(backslashes * 2 + 1) {
        out.push('\\');
      }
      out.push('"');
    } else {
      for _ in 0..backslashes {
        out.push('\\');
      }
      out.push(ch);
    }
    backslashes = 0;
  }
  for _ in 0..(backslashes * 2) {
    out.push('\\');
  }
  out.push('"');
  out.replace('$', "$$")
}

pub(crate) fn format_ninja_shell_flags(tokens: &[String]) -> String {
  tokens
    .iter()
    .map(|token| {
      let needs_quotes = token.is_empty()
        || token.chars().any(|ch| {
          ch.is_whitespace()
            || matches!(
              ch,
              '\'' | '"' | '\\' | '$' | '`' | ';' | '&' | '|' | '<' | '>' | '(' | ')' | '*' | '?' | '#' | '~' | '!'
            )
        });
      if needs_quotes { quote_ninja_shell_arg(token) } else { token.clone() }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

pub(crate) fn format_compile_deps(implicit_deps: &[PathBuf], order_dep: &str) -> String {
  let mut result = String::new();
  if !implicit_deps.is_empty() {
    let mut deps: Vec<&PathBuf> = implicit_deps.iter().collect();
    deps.sort();
    deps.dedup();
    let rendered = deps.iter().map(|dep| escape_ninja(&dep.display().to_string())).collect::<Vec<_>>().join(" ");
    result.push_str(" | ");
    result.push_str(&rendered);
  }
  result.push_str(order_dep);
  result
}

fn append_ninja_chunk(ninja: &mut Vec<String>, chunk: &str) {
  if chunk.is_empty() {
    return;
  }
  let trimmed = chunk.strip_suffix('\n').unwrap_or(chunk);
  ninja.extend(trimmed.split('\n').map(str::to_string));
}

fn ensure_single_pic_flag(flags: &mut Vec<String>) {
  flags.retain(|flag| flag != "-fPIC");
  flags.push("-fPIC".to_string());
}

pub(crate) fn compiler_is_clang(bin: &str) -> bool {
  let Ok(output) = Command::new(bin).arg("--version").output() else {
    return false;
  };
  let mut text = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
  text.push_str(&String::from_utf8_lossy(&output.stderr).to_ascii_lowercase());
  text.contains("clang")
}

pub(crate) fn select_ar_tool(explicit: Option<&str>, lto_enabled: bool, is_clang_cc: bool, is_clang_cxx: bool) -> String {
  if let Some(ar) = explicit {
    return ar.to_string();
  }
  if lto_enabled {
    let (primary, secondary) = if is_clang_cc || is_clang_cxx { ("llvm-ar", "gcc-ar") } else { ("gcc-ar", "llvm-ar") };
    [primary, secondary]
      .into_iter()
      .find(|tool| find_in_path(tool).is_some())
      .map(str::to_string)
      .unwrap_or_else(|| "ar".to_string())
  } else {
    "ar".to_string()
  }
}

pub(crate) fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
  let mut seen = HashSet::new();
  items.into_iter().filter(|item| seen.insert(item.clone())).collect()
}

#[derive(Clone)]
pub(crate) struct GeneratedProject {
  pub(crate) ninja_path: PathBuf,
  pub(crate) lib_output: Option<PathBuf>,
  pub(crate) lib_uses_cxx: bool,
  pub(crate) bin_outputs: Vec<(String, PathBuf)>,
  pub(crate) default_bin_name: Option<String>,
  pub(crate) example_outputs: Vec<(String, PathBuf)>,
  pub(crate) test_outputs: Vec<PathBuf>,
}

pub(crate) fn generate_project(
  project_dir: &Path,
  cfg: &ResolvedBuildConfig,
  shared_pc_dirs: &mut Vec<PathBuf>,
  is_root: bool,
  workspace_stack: &mut Vec<PathBuf>,
  workspace_cache: &mut BTreeMap<PathBuf, GeneratedProject>,
  included_subninjas: &mut HashSet<PathBuf>,
) -> Result<GeneratedProject, String> {
  let canonical = fs::canonicalize(project_dir)
    .map_err(|e| format!("Failed to resolve project directory ({}): {e}", project_dir.display()))?;
  if let Some(pos) = workspace_stack.iter().position(|p| p == &canonical) {
    let mut chain: Vec<String> = workspace_stack[pos..].iter().map(|p| p.display().to_string()).collect();
    chain.push(canonical.display().to_string());
    return Err(format!("Cyclic workspace dependency detected: {}", chain.join(" -> ")));
  }
  if let Some(cached) = workspace_cache.get(&canonical) {
    return Ok(cached.clone());
  }
  workspace_stack.push(canonical.clone());
  let result = generate_project_inner(
    &canonical,
    cfg,
    shared_pc_dirs,
    is_root,
    workspace_stack,
    workspace_cache,
    included_subninjas,
  );
  workspace_stack.pop();
  if let Ok(ref project) = result {
    workspace_cache.insert(canonical, project.clone());
  }
  result
}

pub(crate) fn generate_project_inner(
  project_dir: &Path,
  cfg: &ResolvedBuildConfig,
  shared_pc_dirs: &mut Vec<PathBuf>,
  is_root: bool,
  workspace_stack: &mut Vec<PathBuf>,
  workspace_cache: &mut BTreeMap<PathBuf, GeneratedProject>,
  included_subninjas: &mut HashSet<PathBuf>,
) -> Result<GeneratedProject, String> {
  let project_dir = fs::canonicalize(project_dir)
    .map_err(|e| format!("Failed to resolve project directory ({}): {e}", project_dir.display()))?;
  let project_dir = PathBuf::from(normalize_path(&project_dir));
  let toml_path = project_dir.join("Jekt.toml");
  let toml_raw = fs::read_to_string(&toml_path).map_err(|e| format!("Failed to read Jekt.toml: {e}"))?;
  let manifest: Manifest = toml::from_str(&toml_raw).map_err(|e| format!("Failed to parse Jekt.toml: {e}"))?;

  let pkg_name = &manifest.package.name;
  let build_cfg = manifest.build.clone().unwrap_or_default();
  let tc_cfg = manifest.toolchain.clone().unwrap_or_default();
  let profiles = manifest.profile.clone().unwrap_or_default();
  let prof = ProfileConfig::resolve_for(&profiles, &cfg.profile);

  let cc_bin = cfg
    .cli_cc
    .clone()
    .or(tc_cfg.cc.clone())
    .or_else(|| env::var("CC").ok())
    .unwrap_or_else(|| "gcc".to_string());
  let cxx_bin = cfg
    .cli_cxx
    .clone()
    .or(tc_cfg.cxx.clone())
    .or_else(|| env::var("CXX").ok())
    .unwrap_or_else(|| "g++".to_string());
  let lto_enabled = prof.lto.as_ref().is_some_and(LtoSetting::is_enabled);
  let (is_clang_cc, is_clang_cxx) =
    if lto_enabled { (compiler_is_clang(&cc_bin), compiler_is_clang(&cxx_bin)) } else { (false, false) };
  let ar_bin = select_ar_tool(tc_cfg.ar.as_deref(), lto_enabled, is_clang_cc, is_clang_cxx);

  let target_dir = project_dir.join("target").join(&cfg.profile);
  let pc_dir = target_dir.join("pkgconfig");
  let obj_dir = target_dir.join("obj").join(pkg_name);
  let qt_gen_dir = target_dir.join("qt");

  fs::create_dir_all(&pc_dir).map_err(|e| e.to_string())?;
  fs::create_dir_all(&obj_dir).map_err(|e| e.to_string())?;

  let ws_deps = parse_dep_map(manifest.workspace_dependencies.clone());
  let dev_deps = parse_dep_map(manifest.dev_dependencies.clone());

  // Resolve feature graph
  let (active_features, mut pub_deps, priv_deps) =
    crate::manifest::resolve_active_dependency_maps(&manifest, &cfg.features, cfg.no_default_features);

  // Auto-detect Qt configuration from [qt] or Qt5/Qt6 dependency names
  let qt_cfg = manifest.qt.clone().or_else(|| {
    let has_qt_dep = pub_deps.keys().chain(priv_deps.keys()).any(|k| k.starts_with("Qt6") || k.starts_with("Qt5"));
    if has_qt_dep {
      Some(QtConfig {
        enabled: true,
        version: if pub_deps.keys().chain(priv_deps.keys()).any(|k| k.starts_with("Qt5")) {
          "5".to_string()
        } else {
          "6".to_string()
        },
        modules: Vec::new(),
      })
    } else {
      None
    }
  });

  if let Some(qt) = &qt_cfg
    && qt.enabled
  {
    for module in &qt.modules {
      let pkg_id = format!("Qt{}{}", qt.version, module);
      pub_deps.entry(pkg_id.clone()).or_insert_with(|| DepSpec {
        name: pkg_id,
        version: None,
        modules: Vec::new(),
        optional: false,
        path: None,
        use_pkgconf: true,
        extra_cflags: Vec::new(),
        extra_libs: Vec::new(),
      });
    }
  }

  let mut active_pub_deps: Vec<DepSpec> = pub_deps.into_values().filter(|d| !d.optional).collect();
  let active_priv_deps: Vec<DepSpec> = priv_deps.into_values().filter(|d| !d.optional).collect();

  // Recursively resolve workspace dependencies
  shared_pc_dirs.push(pc_dir.clone());
  let mut subninja_files = Vec::new();
  let mut ws_outputs = Vec::new();
  let mut ws_uses_cxx = false;

  for ws in ws_deps.values() {
    let Some(ref rel) = ws.path else { continue };
    let sub_dir = project_dir.join(rel);
    let sub_res = generate_project(
      &sub_dir,
      cfg,
      shared_pc_dirs,
      false,
      workspace_stack,
      workspace_cache,
      included_subninjas,
    )?;
    if included_subninjas.insert(sub_res.ninja_path.clone()) {
      subninja_files.push(sub_res.ninja_path.clone());
    }
    if sub_res.lib_uses_cxx {
      ws_uses_cxx = true;
    }
    if let Some(lib_out) = sub_res.lib_output {
      ws_outputs.push(lib_out);
    }
    active_pub_deps.push(DepSpec {
      name: ws.name.clone(),
      version: ws.version.clone(),
      modules: Vec::new(),
      optional: false,
      path: None,
      use_pkgconf: true,
      extra_cflags: Vec::new(),
      extra_libs: Vec::new(),
    });
  }

  let resolver = PkgConfResolver {
    bin: cfg.pkgconf_bin.clone(),
    extra_pc_dirs: shared_pc_dirs.clone(),
  };

  let qt_tools = if let Some(ref qt) = qt_cfg {
    if qt.enabled { Some(resolve_qt_toolchain(&resolver, &qt.version)?) } else { None }
  } else {
    None
  };

  // Discover sources and targets
  let files = scan_project_files(&project_dir, &build_cfg.exclude);
  let has_explicit_lib = manifest.lib.is_some();
  let lib_cfg = manifest.lib.clone().unwrap_or_default();
  let lib_base_name = lib_cfg.name.as_deref().unwrap_or(pkg_name);
  let has_lib_entry = files.src_sources.iter().any(|p| p.file_stem().and_then(|s| s.to_str()) == Some("lib"));
  let has_lib = has_explicit_lib || has_lib_entry;
  let lib_kind = if has_lib { lib_cfg.kind.as_str() } else { "none" };

  if cfg!(windows) && lib_kind == "shared" {
    return Err("[lib] kind = \"shared\" is not supported on Windows in v0.2.0".to_string());
  }

  let bin_cfgs = resolve_bin_targets(&project_dir, &manifest, &files);

  let bin_entry_set: HashSet<PathBuf> =
    bin_cfgs.iter().filter_map(|b| fs::canonicalize(project_dir.join(&b.path)).ok()).collect();

  let lib_output: Option<PathBuf> = match lib_kind {
    "static" => Some(target_dir.join(format!("lib{lib_base_name}.a"))),
    "shared" => Some(target_dir.join(format!("lib{lib_base_name}.so"))),
    _ => None,
  };

  // Generate .pc file for library target (only for pkgconf-backed dependencies)
  if effective_export_pc(has_lib, manifest.lib.as_ref()) {
    let pc_pub: Vec<DepSpec> = active_pub_deps.iter().filter(|d| d.use_pkgconf).cloned().collect();
    let pc_priv: Vec<DepSpec> = active_priv_deps.iter().filter(|d| d.use_pkgconf).cloned().collect();
    let manual_cflags: Vec<String> =
      active_pub_deps.iter().filter(|d| !d.use_pkgconf).flat_map(|d| d.extra_cflags.clone()).collect();
    let manual_libs: Vec<String> =
      active_pub_deps.iter().filter(|d| !d.use_pkgconf).flat_map(|d| d.extra_libs.clone()).collect();

    write_pc_file(
      &pc_dir,
      &target_dir,
      &project_dir,
      lib_base_name,
      manifest.package.description.as_deref(),
      &manifest.package.version,
      lib_kind,
      lib_output.as_deref(),
      &pc_pub,
      &pc_priv,
      &manual_cflags,
      &manual_libs,
    )?;
  }

  // Resolve compiler and linker flags via pkgconf
  let mut pub_flags = Vec::new();
  for d in &active_pub_deps {
    pub_flags.push(resolver.query(d, false)?);
  }
  let mut priv_flags = Vec::new();
  for d in &active_priv_deps {
    priv_flags.push(resolver.query(d, false)?);
  }
  let mut bin_link_flags = Vec::new();
  for d in active_pub_deps.iter().chain(active_priv_deps.iter()) {
    bin_link_flags.push(resolver.query(d, true)?);
  }
  let mut dev_flags = Vec::new();
  for d in dev_deps.values() {
    dev_flags.push(resolver.query(d, true)?);
  }

  // Profile & build flags (separated into C flags, C++ flags, and linker flags)
  let opt_flag = prof.opt_level.as_ref().map(OptLevel::as_flag).unwrap_or_else(|| "-O0".to_string());

  let mut common_compile_flags = vec!["-Wall".to_string(), "-Wextra".to_string(), opt_flag];
  if build_cfg.pedantic {
    common_compile_flags.push("-Wpedantic".to_string());
  }
  if build_cfg.werror {
    common_compile_flags.push("-Werror".to_string());
  }
  if prof.debug.unwrap_or(false) {
    common_compile_flags.push("-g".to_string());
  }
  let qt_pic = qt_tools.is_some() && !cfg!(windows);
  let pic_required = !cfg!(windows) && (lib_kind == "shared" || qt_pic);
  if pic_required {
    common_compile_flags.push("-fPIC".to_string());
  }

  let mut ldflags = Vec::new();
  if let Some(ref linker) = tc_cfg.linker {
    if linker.starts_with('-') {
      ldflags.push(linker.clone());
    } else {
      ldflags.push(format!("-fuse-ld={linker}"));
    }
  }
  for san in &prof.sanitizers {
    common_compile_flags.push(format!("-fsanitize={san}"));
    ldflags.push(format!("-fsanitize={san}"));
  }
  let (lto_cc, lto_cxx) = if let Some(ref lto) = prof.lto {
    let cc_flag = lto.as_flag(is_clang_cc);
    let cxx_flag = lto.as_flag(is_clang_cxx);
    if matches!(lto, LtoSetting::Mode(mode) if mode == "thin")
      && (cc_flag.as_deref() == Some("-flto") || cxx_flag.as_deref() == Some("-flto"))
    {
      eprintln!("warning: lto = \"thin\" is not supported by GCC; falling back to -flto");
    }
    (cc_flag, cxx_flag)
  } else {
    (None, None)
  };
  match (&lto_cc, &lto_cxx) {
    (Some(cc_lto), Some(cxx_lto)) if cc_lto == cxx_lto => ldflags.push(cc_lto.clone()),
    (Some(_), Some(_)) => ldflags.push("-flto".to_string()),
    (Some(cc_lto), None) => ldflags.push(cc_lto.clone()),
    (None, Some(cxx_lto)) => ldflags.push(cxx_lto.clone()),
    (None, None) => {}
  }
  if prof.strip {
    ldflags.push("-Wl,--strip-all".to_string());
  }
  if prof.rpath && !cfg!(windows) {
    ldflags.push("-Wl,-rpath,$ORIGIN".to_string());
  }
  ldflags.extend(build_cfg.ldflags.clone());
  ldflags.extend(prof.ldflags.clone());

  let mut cflags = vec![format!("-std={}", manifest.package.c_std)];
  cflags.extend(common_compile_flags.clone());
  if let Some(ref flag) = lto_cc {
    cflags.push(flag.clone());
  }
  cflags.extend(build_cfg.cflags.clone());
  cflags.extend(prof.cflags.clone());

  let mut cxxflags = vec![format!("-std={}", manifest.package.std)];
  cxxflags.extend(common_compile_flags);
  if let Some(ref flag) = lto_cxx {
    cxxflags.push(flag.clone());
  }
  cxxflags.extend(build_cfg.cxxflags.clone());
  cxxflags.extend(prof.cxxflags.clone());
  if pic_required {
    ensure_single_pic_flag(&mut cflags);
    ensure_single_pic_flag(&mut cxxflags);
  }

  // Preprocessor defines
  let mut defines: Vec<String> = active_features
    .iter()
    .map(|f| {
      let norm: String = f.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
      format!("-DFEATURE_{norm}=1")
    })
    .collect();

  for (key, val) in &build_cfg.defines {
    if val.is_empty() {
      defines.push(format!("-D{key}"));
    } else {
      defines.push(format!("-D{key}={val}"));
    }
  }
  for def in prof.defines.iter().flatten() {
    defines.push(format!("-D{def}"));
  }
  let defines = dedup_preserve_order(defines);

  // Include directories
  let mut includes = Vec::new();
  let inc_dir = project_dir.join("include");
  if inc_dir.exists() {
    includes.push(format!("-I{}", normalize_path(&inc_dir)));
  }
  let src_dir = project_dir.join("src");
  if src_dir.exists() {
    includes.push(format!("-I{}", normalize_path(&src_dir)));
  }
  for extra_inc in &build_cfg.include_dirs {
    let p = project_dir.join(extra_inc);
    includes.push(format!("-I{}", normalize_path(&p)));
  }
  let qt_ui_out_dir = qt_gen_dir.join("ui");
  if qt_tools.is_some() && !files.ui_files.is_empty() {
    includes.push(format!("-I{}", normalize_path(&qt_ui_out_dir)));
  }
  for fl in pub_flags.iter().chain(priv_flags.iter()) {
    includes.extend(fl.cflags.clone());
  }
  let includes = dedup_preserve_order(includes);

  // Emit build.ninja
  let mut ninja = Vec::new();
  ninja.push(format!("# Auto-generated by Jekt for {pkg_name} ({})", cfg.profile));
  ninja.push("ninja_required_version = 1.5".to_string());
  ninja.push(String::new());

  if is_root {
    let self_exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("jekt")).display().to_string();
    ninja.push(format!("cc = {cc_bin}"));
    ninja.push(format!("cxx = {cxx_bin}"));
    ninja.push(format!("ar = {ar_bin}"));
    ninja.push(format!("self_exe = {}", escape_ninja(&self_exe)));
    ninja.push(String::new());

    ninja.push("rule c_compile".to_string());
    ninja.push("  command = $cc -MMD -MF $out.d $cflags $includes $defines -c $in -o $out".to_string());
    ninja.push("  depfile = $out.d".to_string());
    ninja.push("  deps = gcc".to_string());
    ninja.push("  description = CC $out".to_string());
    ninja.push(String::new());

    ninja.push("rule cxx_compile".to_string());
    ninja.push("  command = $cxx -MMD -MF $out.d $cxxflags $includes $defines -c $in -o $out".to_string());
    ninja.push("  depfile = $out.d".to_string());
    ninja.push("  deps = gcc".to_string());
    ninja.push("  description = CXX $out".to_string());
    ninja.push(String::new());

    ninja.push("rule archive_static".to_string());
    ninja.push(format!("  command = {}", archive_static_command()));
    ninja.push("  description = AR $out".to_string());
    ninja.push(String::new());

    ninja.push("rule link_c".to_string());
    ninja.push("  command = $cc $in -o $out $ldflags $libs".to_string());
    ninja.push("  description = LINK (C) $out".to_string());
    ninja.push(String::new());

    ninja.push("rule link_cxx".to_string());
    ninja.push("  command = $cxx $in -o $out $ldflags $libs".to_string());
    ninja.push("  description = LINK (C++) $out".to_string());
    ninja.push(String::new());

    ninja.push("rule regenerate_ninja".to_string());
    let mut regen_args = vec![
      "$self_exe".to_string(),
      "generate".to_string(),
      "--profile".to_string(),
      quote_ninja_shell_arg(&cfg.profile),
      "--force".to_string(),
      "--pkgconf".to_string(),
      quote_ninja_shell_arg(&cfg.pkgconf_bin),
    ];
    if !cfg.features.is_empty() {
      regen_args.push("--features".to_string());
      regen_args.push(quote_ninja_shell_arg(&cfg.features.join(",")));
    }
    if cfg.no_default_features {
      regen_args.push("--no-default-features".to_string());
    }
    if let Some(ref cc) = cfg.cli_cc {
      regen_args.push("--cc".to_string());
      regen_args.push(quote_ninja_shell_arg(cc));
    }
    if let Some(ref cxx) = cfg.cli_cxx {
      regen_args.push("--cxx".to_string());
      regen_args.push(quote_ninja_shell_arg(cxx));
    }
    ninja.push(format!("  command = {}", regen_args.join(" ")));
    ninja.push("  generator = 1".to_string());
    ninja.push("  description = REGENERATE build.ninja".to_string());
    ninja.push(String::new());
  }

  if let Some(ref qt) = qt_tools {
    let prefix = pkg_name.replace('-', "_");
    let mut qt_rules = String::new();
    crate::ninja_qt::emit_qt_rules(
      &mut qt_rules,
      &crate::ninja_qt::QtRuleSpec {
        prefix: &prefix,
        moc: qt.moc.as_path(),
        uic: qt.uic.as_path(),
        rcc: qt.rcc.as_path(),
      },
    );
    append_ninja_chunk(&mut ninja, &qt_rules);
  }

  for sub in &subninja_files {
    ninja.push(format!("subninja {}", escape_ninja(&sub.display().to_string())));
  }
  if !subninja_files.is_empty() {
    ninja.push(String::new());
  }

  ninja.push(format!("cflags = {}", format_ninja_shell_flags(&cflags)));
  ninja.push(format!("cxxflags = {}", format_ninja_shell_flags(&cxxflags)));
  ninja.push(format!("ldflags = {}", format_ninja_shell_flags(&ldflags)));
  ninja.push(format!("includes = {}", format_ninja_shell_flags(&includes)));
  ninja.push(format!("defines = {}", format_ninja_shell_flags(&defines)));
  ninja.push(String::new());

  let prefix = pkg_name.replace('-', "_");
  let mut qt_edges = String::new();
  let qt_artifacts = crate::ninja_qt::emit_qt_edges(
    &mut qt_edges,
    &crate::ninja_qt::QtEdgeInput {
      prefix: &prefix,
      project_dir: &project_dir,
      qt_gen_dir: &qt_gen_dir,
      qt_ui_out_dir: &qt_ui_out_dir,
      obj_dir: &obj_dir,
      qt_tools: qt_tools.as_ref(),
      files: &files,
      bin_entry_set: &bin_entry_set,
    },
  )?;
  append_ninja_chunk(&mut ninja, &qt_edges);
  let ui_order_dep = qt_artifacts.ui_order_dep;
  let extra_qt_objs = qt_artifacts.extra_qt_objs;
  let inline_moc_info = qt_artifacts.inline_moc_info;

  // Compile all non-bin source files under src/ once (C or C++ per file extension)
  let mut shared_src_objs = Vec::new();
  let mut shared_has_cxx = qt_tools.is_some() || ws_uses_cxx;
  for src in &files.src_sources {
    if let Ok(canon) = fs::canonicalize(src)
      && bin_entry_set.contains(&canon)
    {
      continue;
    }
    if is_cpp_file(src) {
      shared_has_cxx = true;
    }
    let rel = src.strip_prefix(&project_dir).unwrap_or(src);
    let obj = obj_dir.join(rel.with_extension("o"));
    let rule = compile_rule_for(src);
    let src_key = fs::canonicalize(src).unwrap_or_else(|_| src.clone());
    let inline_moc = inline_moc_info.get(&src_key);
    let order_dep = format_compile_deps(
      inline_moc.map(|(outputs, _)| outputs.as_slice()).unwrap_or(&[]),
      &ui_order_dep,
    );
    ninja.push(format!(
      "build {}: {rule} {}{order_dep}",
      escape_ninja(&obj.display().to_string()),
      escape_ninja(&src.display().to_string())
    ));
    if let Some((_, moc_dir)) = inline_moc {
      let mut merged_includes = includes.clone();
      merged_includes.push(format!("-I{}", normalize_path(moc_dir)));
      let merged_includes = dedup_preserve_order(merged_includes);
      ninja.push(format!("  includes = {}", format_ninja_shell_flags(&merged_includes)));
    }
    shared_src_objs.push(obj);
  }
  if !shared_src_objs.is_empty() {
    ninja.push(String::new());
  }

  let mut default_targets = Vec::new();
  let mut lib_objs = Vec::new();
  let ws_order_dep = if ws_outputs.is_empty() {
    String::new()
  } else {
    let ws_s: Vec<String> = ws_outputs.iter().map(|p| escape_ninja(&p.display().to_string())).collect();
    format!(" || {}", ws_s.join(" "))
  };

  // Archive or link [lib] if present
  if matches!(lib_kind, "static" | "shared") {
    lib_objs.extend(shared_src_objs.clone());
    lib_objs.extend(extra_qt_objs.clone());

    if let Some(lib_out) = &lib_output
      && !lib_objs.is_empty()
    {
      let objs_str: Vec<String> = lib_objs.iter().map(|p| escape_ninja(&p.display().to_string())).collect();

      if lib_kind == "static" {
        ninja.push(format!(
          "build {}: archive_static {}{ws_order_dep}",
          escape_ninja(&lib_out.display().to_string()),
          objs_str.join(" ")
        ));
      } else {
        let so_libs = dedup_preserve_order(pub_flags.iter().chain(priv_flags.iter()).flat_map(|f| f.libs.clone()).collect());
        let lrule = link_rule_for(shared_has_cxx);
        ninja.push(format!(
          "build {}: {lrule} {}{ws_order_dep}",
          escape_ninja(&lib_out.display().to_string()),
          objs_str.join(" ")
        ));
        ninja.push(format!("  ldflags = {} -shared", format_ninja_shell_flags(&ldflags)));
        ninja.push(format!("  libs = {}", format_ninja_shell_flags(&so_libs)));
      }
      default_targets.push(escape_ninja(&lib_out.display().to_string()));
      ninja.push(String::new());
    }
  }

  // Compile and link [[bin]]
  let all_bin_libs = dedup_preserve_order(bin_link_flags.iter().flat_map(|f| f.libs.clone()).collect());
  let mut bin_outputs = Vec::new();
  let has_built_lib = lib_output.is_some() && !lib_objs.is_empty();

  for b in &bin_cfgs {
    let b_src = project_dir.join(&b.path);
    let b_obj = obj_dir.join(Path::new(&b.path).with_extension("o"));
    let b_out = target_dir.join(crate::scanner::exe_filename(&b.name));
    let crule = compile_rule_for(&b_src);
    let bin_uses_cxx = shared_has_cxx || is_cpp_file(&b_src);
    let b_src_key = fs::canonicalize(&b_src).unwrap_or_else(|_| b_src.clone());
    let inline_moc = inline_moc_info.get(&b_src_key);
    let order_dep = format_compile_deps(
      inline_moc.map(|(outputs, _)| outputs.as_slice()).unwrap_or(&[]),
      &ui_order_dep,
    );

    ninja.push(format!(
      "build {}: {crule} {}{order_dep}",
      escape_ninja(&b_obj.display().to_string()),
      escape_ninja(&b_src.display().to_string())
    ));
    if let Some((_, moc_dir)) = inline_moc {
      let mut merged_includes = includes.clone();
      merged_includes.push(format!("-I{}", normalize_path(moc_dir)));
      let merged_includes = dedup_preserve_order(merged_includes);
      ninja.push(format!("  includes = {}", format_ninja_shell_flags(&merged_includes)));
    }
    if !b.cflags.is_empty() {
      let mut merged = cflags.clone();
      merged.extend(b.cflags.clone());
      if pic_required {
        ensure_single_pic_flag(&mut merged);
      }
      ninja.push(format!("  cflags = {}", format_ninja_shell_flags(&merged)));
    }
    if !b.cxxflags.is_empty() {
      let mut merged = cxxflags.clone();
      merged.extend(b.cxxflags.clone());
      if pic_required {
        ensure_single_pic_flag(&mut merged);
      }
      ninja.push(format!("  cxxflags = {}", format_ninja_shell_flags(&merged)));
    }

    let mut link_inputs = vec![escape_ninja(&b_obj.display().to_string())];
    if has_built_lib {
      link_inputs.push(escape_ninja(&lib_output.as_ref().unwrap().display().to_string()));
    } else {
      for obj in shared_src_objs.iter().chain(extra_qt_objs.iter()) {
        link_inputs.push(escape_ninja(&obj.display().to_string()));
      }
    }

    let lrule = link_rule_for(bin_uses_cxx);
    ninja.push(format!(
      "build {}: {lrule} {}{ws_order_dep}",
      escape_ninja(&b_out.display().to_string()),
      link_inputs.join(" ")
    ));
    if !b.ldflags.is_empty() {
      let mut merged = ldflags.clone();
      merged.extend(b.ldflags.clone());
      ninja.push(format!("  ldflags = {}", format_ninja_shell_flags(&merged)));
    }
    ninja.push(format!("  libs = {}", format_ninja_shell_flags(&all_bin_libs)));
    default_targets.push(escape_ninja(&b_out.display().to_string()));
    bin_outputs.push((b.name.clone(), b_out));
    ninja.push(String::new());
  }

  let dev_includes =
    dedup_preserve_order(includes.iter().cloned().chain(dev_flags.iter().flat_map(|f| f.cflags.clone())).collect());
  let dev_libs =
    dedup_preserve_order(all_bin_libs.iter().cloned().chain(dev_flags.iter().flat_map(|f| f.libs.clone())).collect());

  // Compile and link examples/ (auto-discovered + explicit [[example]])
  let example_entries = resolve_example_targets(&project_dir, &target_dir, &manifest, &build_cfg.exclude);

  let mut example_outputs = Vec::new();
  for (ex_name, (ex_src, ex_out)) in example_entries {
    let rel = ex_src.strip_prefix(&project_dir).unwrap_or(&ex_src);
    let ex_obj = obj_dir.join(rel.with_extension("o"));
    let crule = compile_rule_for(&ex_src);
    let ex_uses_cxx = shared_has_cxx || is_cpp_file(&ex_src);
    let ex_src_key = fs::canonicalize(&ex_src).unwrap_or_else(|_| ex_src.clone());
    let inline_moc = inline_moc_info.get(&ex_src_key);
    let order_dep = format_compile_deps(
      inline_moc.map(|(outputs, _)| outputs.as_slice()).unwrap_or(&[]),
      &ui_order_dep,
    );

    ninja.push(format!(
      "build {}: {crule} {}{order_dep}",
      escape_ninja(&ex_obj.display().to_string()),
      escape_ninja(&ex_src.display().to_string())
    ));
    if let Some((_, moc_dir)) = inline_moc {
      let mut merged_includes = dev_includes.clone();
      merged_includes.push(format!("-I{}", normalize_path(moc_dir)));
      let merged_includes = dedup_preserve_order(merged_includes);
      ninja.push(format!("  includes = {}", format_ninja_shell_flags(&merged_includes)));
    } else {
      ninja.push(format!("  includes = {}", format_ninja_shell_flags(&dev_includes)));
    }

    let mut link_inputs = vec![escape_ninja(&ex_obj.display().to_string())];
    if has_built_lib {
      link_inputs.push(escape_ninja(&lib_output.as_ref().unwrap().display().to_string()));
    } else {
      for obj in shared_src_objs.iter().chain(extra_qt_objs.iter()) {
        link_inputs.push(escape_ninja(&obj.display().to_string()));
      }
    }

    let lrule = link_rule_for(ex_uses_cxx);
    ninja.push(format!(
      "build {}: {lrule} {}{ws_order_dep}",
      escape_ninja(&ex_out.display().to_string()),
      link_inputs.join(" ")
    ));
    ninja.push(format!("  libs = {}", format_ninja_shell_flags(&dev_libs)));
    example_outputs.push((ex_name, ex_out));
    ninja.push(String::new());
  }

  if is_root && !example_outputs.is_empty() {
    let ex_list: Vec<String> = example_outputs.iter().map(|(_, p)| escape_ninja(&p.display().to_string())).collect();
    ninja.push(format!("build examples: phony {}", ex_list.join(" ")));
    ninja.push(String::new());
  }

  // Compile and link tests/ (auto-discovered + explicit [[test]])
  let test_entries = resolve_test_targets(&project_dir, &target_dir, &manifest, &files);

  let mut test_outputs = Vec::new();
  for (_t_name, (t_src, t_out)) in test_entries {
    let rel = t_src.strip_prefix(&project_dir).unwrap_or(&t_src);
    let t_obj = obj_dir.join(rel.with_extension("o"));
    let crule = compile_rule_for(&t_src);
    let test_uses_cxx = shared_has_cxx || is_cpp_file(&t_src);
    let t_src_key = fs::canonicalize(&t_src).unwrap_or_else(|_| t_src.clone());
    let inline_moc = inline_moc_info.get(&t_src_key);
    let order_dep = format_compile_deps(
      inline_moc.map(|(outputs, _)| outputs.as_slice()).unwrap_or(&[]),
      &ui_order_dep,
    );

    ninja.push(format!(
      "build {}: {crule} {}{order_dep}",
      escape_ninja(&t_obj.display().to_string()),
      escape_ninja(&t_src.display().to_string())
    ));
    if let Some((_, moc_dir)) = inline_moc {
      let mut merged_includes = dev_includes.clone();
      merged_includes.push(format!("-I{}", normalize_path(moc_dir)));
      let merged_includes = dedup_preserve_order(merged_includes);
      ninja.push(format!("  includes = {}", format_ninja_shell_flags(&merged_includes)));
    } else {
      ninja.push(format!("  includes = {}", format_ninja_shell_flags(&dev_includes)));
    }

    let mut link_inputs = vec![escape_ninja(&t_obj.display().to_string())];
    if has_built_lib {
      link_inputs.push(escape_ninja(&lib_output.as_ref().unwrap().display().to_string()));
    } else {
      for obj in shared_src_objs.iter().chain(extra_qt_objs.iter()) {
        link_inputs.push(escape_ninja(&obj.display().to_string()));
      }
    }

    let lrule = link_rule_for(test_uses_cxx);
    ninja.push(format!(
      "build {}: {lrule} {}{ws_order_dep}",
      escape_ninja(&t_out.display().to_string()),
      link_inputs.join(" ")
    ));
    ninja.push(format!("  libs = {}", format_ninja_shell_flags(&dev_libs)));
    test_outputs.push(t_out);
    ninja.push(String::new());
  }

  let ninja_path = target_dir.join("build.ninja");
  if is_root {
    ninja.push(format!(
      "build {}: regenerate_ninja {}",
      escape_ninja(&ninja_path.display().to_string()),
      escape_ninja(&toml_path.display().to_string())
    ));
    if !default_targets.is_empty() {
      ninja.push(format!("default {}", default_targets.join(" ")));
    } else {
      ninja.push("build all: phony".to_string());
      ninja.push("default all".to_string());
    }
    ninja.push(String::new());
  }

  fs::write(&ninja_path, ninja.join("\n")).map_err(|e| format!("Failed to write build.ninja: {e}"))?;

  Ok(GeneratedProject {
    ninja_path,
    lib_output: if has_built_lib { lib_output } else { None },
    lib_uses_cxx: shared_has_cxx,
    bin_outputs,
    default_bin_name: manifest.package.default_run.clone(),
    example_outputs,
    test_outputs,
  })
}

pub(crate) fn sync_compile_commands(
  root_dir: &Path,
  target_dir: &Path,
  ninja_path: &Path,
  profile: &str,
) -> Result<(), String> {
  let compdb_path = target_dir.join("compile_commands.json");
  let output = Command::new("ninja")
    .arg("-f")
    .arg(ninja_path)
    .args(["-t", "compdb", "c_compile", "cxx_compile"])
    .output()
    .map_err(|e| format!("Failed to generate compile_commands.json via ninja: {e}"))?;

  if !output.status.success() {
    return Err(format!(
      "ninja -t compdb failed:\n{}",
      String::from_utf8_lossy(&output.stderr).trim()
    ));
  }

  fs::write(&compdb_path, &output.stdout).map_err(|e| format!("Failed to write compile_commands.json: {e}"))?;

  if cfg!(windows) {
    copy_compile_commands_to_root(root_dir, &output.stdout)?;
  } else {
    #[cfg(unix)]
    sync_compile_commands_symlink(root_dir, profile)?;
    #[cfg(not(unix))]
    {
      let _ = profile;
      return Err("compile_commands.json symlink is only supported on Unix".to_string());
    }
  }

  Ok(())
}

#[cfg(unix)]
fn sync_compile_commands_symlink(root_dir: &Path, profile: &str) -> Result<(), String> {
  let root_link = root_dir.join("compile_commands.json");
  let rel_target = PathBuf::from("target").join(profile).join("compile_commands.json");

  if let Ok(meta) = fs::symlink_metadata(&root_link)
    && (meta.file_type().is_symlink() || meta.is_file())
  {
    fs::remove_file(&root_link).map_err(|e| format!("Failed to replace existing compile_commands.json at root: {e}"))?;
  }

  std::os::unix::fs::symlink(&rel_target, &root_link)
    .map_err(|e| format!("Failed to symlink {} -> {}: {e}", root_link.display(), rel_target.display()))?;
  Ok(())
}

pub(crate) fn copy_compile_commands_to_root(root_dir: &Path, bytes: &[u8]) -> Result<(), String> {
  let root_copy = root_dir.join("compile_commands.json");
  if let Ok(meta) = fs::symlink_metadata(&root_copy)
    && (meta.file_type().is_symlink() || meta.is_file())
  {
    fs::remove_file(&root_copy).map_err(|e| format!("Failed to replace existing compile_commands.json at root: {e}"))?;
  }
  fs::write(&root_copy, bytes).map_err(|e| format!("Failed to write compile_commands.json at root: {e}"))
}

pub(crate) fn root_compile_commands_matches(root_path: &Path, target_path: &Path) -> bool {
  let Ok(meta) = fs::symlink_metadata(root_path) else {
    return false;
  };
  if !meta.file_type().is_file() {
    return false;
  }
  match (fs::read(root_path), fs::read(target_path)) {
    (Ok(a), Ok(b)) => a == b,
    _ => false,
  }
}

pub(crate) fn root_compile_commands_synced(root_dir: &Path, target_dir: &Path) -> bool {
  let root = root_dir.join("compile_commands.json");
  if cfg!(windows) {
    root_compile_commands_matches(&root, &target_dir.join("compile_commands.json"))
  } else {
    fs::symlink_metadata(&root).is_ok()
  }
}

#[cfg(test)]
mod tests {
  use std::collections::{BTreeMap, HashSet};
  use std::path::{Path, PathBuf};
  use std::process::Command;
  use std::{env, fs};

  use super::*;
  use crate::cli::ResolvedBuildConfig;
  use crate::pkgconf::find_in_path;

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

  #[cfg(unix)]
  fn write_file_with_mode(path: &Path, contents: &str, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    write_file(path, contents);
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set permissions");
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

  fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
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
      .args(["--exact", "--nocapture", "ninja::tests::gcc_thin_warning_child"])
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
  fn normalize_path_text_strips_verbatim_prefixes_and_backslashes() {
    assert_eq!(normalize_path_text(r"\\?\C:\work\app"), "C:/work/app");
    assert_eq!(normalize_path_text(r"\\?\UNC\server\share\app"), "//server/share/app");
    assert_eq!(normalize_path_text(r"C:\work\app"), "C:/work/app");
    assert_eq!(normalize_path_text("/work/app"), "/work/app");
  }

  #[test]
  fn escape_ninja_escapes_colons_and_normalizes_separators() {
    assert_eq!(escape_ninja("C:/work/app"), "C$:/work/app");
    assert_eq!(escape_ninja(r"C:\work\app"), "C$:/work/app");
    assert_eq!(escape_ninja(r"\\?\C:\work\a b"), "C$:/work/a$ b");
    assert_eq!(escape_ninja("plain/path"), "plain/path");
    assert_eq!(escape_ninja("a$b"), "a$$b");
  }

  #[test]
  fn archive_static_command_avoids_shell_chaining_on_windows() {
    let command = archive_static_command();
    assert!(command.contains("$ar rcs"), "unexpected archive command: {command}");
    #[cfg(windows)]
    assert!(
      !command.contains("&&"),
      "Windows archive command must not rely on shell chaining: {command}"
    );
    #[cfg(not(windows))]
    assert!(
      command.starts_with("rm -f $out &&"),
      "unexpected Unix archive command: {command}"
    );
  }

  #[test]
  fn quote_ninja_shell_arg_preserves_spaces_and_escapes_specials() {
    #[cfg(not(windows))]
    {
      assert_eq!(quote_ninja_shell_arg("plain"), "'plain'");
      assert_eq!(quote_ninja_shell_arg("two words"), "'two words'");
      assert_eq!(quote_ninja_shell_arg("a'b"), "'a'\\''b'");
      assert_eq!(quote_ninja_shell_arg("$HOME"), "'$$HOME'");
      assert_eq!(quote_ninja_shell_arg("x y$z'q"), "'x y$$z'\\''q'");
    }
    #[cfg(windows)]
    {
      assert_eq!(quote_ninja_shell_arg("plain"), "\"plain\"");
      assert_eq!(quote_ninja_shell_arg("two words"), "\"two words\"");
      assert_eq!(quote_ninja_shell_arg("a'b"), "\"a'b\"");
      assert_eq!(quote_ninja_shell_arg("$HOME"), "\"$$HOME\"");
      assert_eq!(quote_ninja_shell_arg("x y$z'q"), "\"x y$$z'q\"");
    }
  }

  #[test]
  fn quote_windows_arg_uses_msvcrt_double_quoting_rules() {
    assert_eq!(quote_windows_arg("plain"), r#""plain""#);
    assert_eq!(quote_windows_arg("two words"), r#""two words""#);
    assert_eq!(quote_windows_arg("a'b"), r#""a'b""#);
    assert_eq!(quote_windows_arg(r#"a"b"#), r#""a\"b""#);
    assert_eq!(quote_windows_arg(r#"a\"b"#), r#""a\\\"b""#);
    assert_eq!(quote_windows_arg(r"a\b"), r#""a\b""#);
    assert_eq!(quote_windows_arg(r"trail\"), r#""trail\\""#);
    assert_eq!(quote_windows_arg("$HOME"), r#""$$HOME""#);
    assert_eq!(quote_windows_arg(""), "\"\"");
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
    #[cfg(windows)]
    let expected = "command = $self_exe generate --profile \"dev\" --force --pkgconf \"pkg$$conf\" --features \"feat one,two\" --no-default-features --cc \"cc path$$1\" --cxx \"cxx'tool\"";
    #[cfg(not(windows))]
    let expected = "command = $self_exe generate --profile 'dev' --force --pkgconf 'pkg$$conf' --features 'feat one,two' --no-default-features --cc 'cc path$$1' --cxx 'cxx'\\''tool'";
    assert!(ninja.contains(expected), "missing quoted regen command in:\n{ninja}");
  }

  #[test]
  fn format_ninja_shell_flags_quotes_only_when_needed() {
    let flags = strings(&["-O3", "-Wall", "-I/usr/include", "-I/a b", "-Wl,-rpath,$ORIGIN", "a'b", ""]);
    #[cfg(windows)]
    let expected = "-O3 -Wall -I/usr/include \"-I/a b\" \"-Wl,-rpath,$$ORIGIN\" \"a'b\" \"\"";
    #[cfg(not(windows))]
    let expected = "-O3 -Wall -I/usr/include '-I/a b' '-Wl,-rpath,$$ORIGIN' 'a'\\''b' ''";
    assert_eq!(format_ninja_shell_flags(&flags), expected);
    let (open, close) = if cfg!(windows) { ('"', '"') } else { ('\'', '\'') };
    for token in [
      "a\"b", "a\\b", "a$b", "a`b", "a;b", "a&b", "a|b", "a<b", "a>b", "a(b", "a)b", "a*b", "a?b", "a#b", "a~b", "a!b",
    ] {
      let formatted = format_ninja_shell_flags(&[token.to_string()]);
      assert!(
        formatted.starts_with(open) && formatted.ends_with(close),
        "token {token:?} was not quoted: {formatted}"
      );
    }
  }

  #[test]
  fn format_compile_deps_orders_implicit_before_order_only() {
    let moc = PathBuf::from("/tmp/demo.moc");
    let other = PathBuf::from("/tmp/other.moc");
    let ui = " || /tmp/ui_ui.h";
    assert_eq!(format_compile_deps(&[], ""), "");
    assert_eq!(format_compile_deps(std::slice::from_ref(&moc), ""), " | /tmp/demo.moc");
    assert_eq!(format_compile_deps(&[], ui), " || /tmp/ui_ui.h");
    assert_eq!(
      format_compile_deps(std::slice::from_ref(&moc), ui),
      " | /tmp/demo.moc || /tmp/ui_ui.h"
    );
    assert_eq!(
      format_compile_deps(&[other.clone(), moc.clone(), moc.clone()], ui),
      " | /tmp/demo.moc /tmp/other.moc || /tmp/ui_ui.h"
    );
  }

  #[test]
  #[cfg(unix)]
  fn examples_and_tests_inline_moc_edges_use_dev_includes_and_implicit_deps() {
    let tmp = TempDir::new("qt-inline-edges");
    let project = tmp.path().join("project");
    let tools = tmp.path().join("tools");
    fs::create_dir_all(&tools).expect("create tools dir");
    for tool in ["moc", "uic", "rcc"] {
      write_file_with_mode(&tools.join(tool), "#!/bin/sh\nexit 0\n", 0o755);
    }
    let fake = tmp.path().join("fake-pkgconf");
    write_file_with_mode(
      &fake,
      &format!(
        "#!/bin/sh\ncase \"$1\" in\n  --variable=*) echo '{}'; exit 0 ;;\n  --cflags)\n    case \"$*\" in\n      *devpkg*) echo '-DDEV_PKG_FLAG' ;;\n      *) echo '-DQT_PKG_FLAG' ;;\n    esac\n    exit 0 ;;\n  --libs) exit 0 ;;\n  *) exit 0 ;;\nesac\n",
        tools.display()
      ),
      0o755,
    );
    write_file(
      &project.join("Jekt.toml"),
      r#"[package]
name = "qtdev"
version = "0.1.0"
std = "c++17"
c-std = "c17"

[qt]
enabled = true
version = "6"
modules = ["Core"]

[dev-dependencies]
devpkg = ">= 1.0"
"#,
    );
    write_file(
      &project.join("examples/demo.cpp"),
      "class D { Q_OBJECT };\n#include \"demo.moc\"\n",
    );
    write_file(
      &project.join("examples/sub_demo/main.cpp"),
      "class S { Q_OBJECT };\n#include \"main.moc\"\n",
    );
    write_file(
      &project.join("tests/unit_test.cpp"),
      "class T { Q_OBJECT };\n#include \"unit_test.moc\"\n",
    );

    let mut cfg = test_cfg("dev");
    cfg.pkgconf_bin = fake.to_string_lossy().into_owned();
    let generated = generate_with_cfg(&project, &cfg).expect("generate Qt example/test edges");
    let ninja = fs::read_to_string(&generated.ninja_path).expect("read build.ninja");
    let global_includes = ninja.lines().find(|line| line.starts_with("includes = ")).expect("global includes variable");
    assert!(global_includes.contains("-DQT_PKG_FLAG"), "{global_includes}");
    assert!(!global_includes.contains("-DDEV_PKG_FLAG"), "{global_includes}");
    assert!(!global_includes.contains("moc_inline"), "{global_includes}");

    let project_canon = fs::canonicalize(&project).expect("canonical project");
    let lines: Vec<&str> = ninja.lines().collect();
    for (source_rel, moc_rel) in [
      ("examples/demo.cpp", "examples_demo/demo.moc"),
      ("examples/sub_demo/main.cpp", "examples_sub_demo_main/main.moc"),
      ("tests/unit_test.cpp", "tests_unit_test/unit_test.moc"),
    ] {
      let moc_out = project_canon.join("target/dev/qt/moc_inline").join(moc_rel);
      let moc_dir = moc_out.parent().expect("moc parent");
      let edge_index = lines
        .iter()
        .position(|line| line.contains(source_rel) && line.contains(": cxx_compile"))
        .unwrap_or_else(|| panic!("missing compile edge for {source_rel}:\n{ninja}"));
      assert!(
        lines[edge_index].contains(&format!(" | {}", moc_out.display())),
        "missing implicit moc dep for {source_rel}: {}",
        lines[edge_index]
      );
      let include_line = lines.get(edge_index + 1).expect("compile edge missing includes override");
      assert!(
        include_line.starts_with("  includes = "),
        "unexpected include line: {include_line}"
      );
      assert!(
        include_line.contains("-DDEV_PKG_FLAG"),
        "missing dev include for {source_rel}: {include_line}"
      );
      assert!(
        include_line.contains(&format!("-I{}", moc_dir.display())),
        "missing moc include for {source_rel}: {include_line}"
      );
    }
  }

  #[test]
  #[cfg(unix)]
  fn header_moc_inlining_suppresses_standalone_and_merges_inline_outputs() {
    let tmp = TempDir::new("qt-header-inline");
    let project = tmp.path().join("project");
    let tools = tmp.path().join("tools");
    fs::create_dir_all(&tools).expect("create tools dir");
    for tool in ["moc", "uic", "rcc"] {
      write_file_with_mode(&tools.join(tool), "#!/bin/sh\nexit 0\n", 0o755);
    }
    let fake = tmp.path().join("fake-pkgconf");
    write_file_with_mode(
      &fake,
      &format!(
        "#!/bin/sh\ncase \"$1\" in\n  --variable=*) echo '{}'; exit 0 ;;\n  --cflags) exit 0 ;;\n  --libs) exit 0 ;;\n  *) exit 0 ;;\nesac\n",
        tools.display()
      ),
      0o755,
    );
    write_file(
      &project.join("Jekt.toml"),
      r#"[package]
name = "qthdr"
version = "0.1.0"
std = "c++17"
c-std = "c17"

[qt]
enabled = true
version = "6"
modules = ["Core"]
"#,
    );
    write_file(
      &project.join("src/widget.h"),
      "class Widget : public QObject {\n  Q_OBJECT\npublic:\n  Widget() = default;\n};\n",
    );
    write_file(
      &project.join("src/widget.cpp"),
      "#include \"widget.h\"\nclass Local : public QObject {\n  Q_OBJECT\npublic:\n  Local() = default;\n};\n#include \"widget.moc\"\n#include \"moc_widget.cpp\"\n",
    );
    let mut cfg = test_cfg("dev");
    cfg.pkgconf_bin = fake.to_string_lossy().into_owned();
    let generated = generate_with_cfg(&project, &cfg).expect("generate header inline MOC edges");
    let ninja = fs::read_to_string(&generated.ninja_path).expect("read build.ninja");
    let project_canon = fs::canonicalize(&project).expect("canonical project");
    let moc_dir = project_canon.join("target/dev/qt/moc_inline/src_widget");
    let inline_moc = moc_dir.join("widget.moc");
    let header_inline = moc_dir.join("moc_widget.cpp");
    let standalone = project_canon.join("target/dev/qt/moc/moc_src_widget.cc");
    let standalone_obj = project_canon.join("target/dev/obj/qthdr/qt_moc/moc_src_widget.o");
    assert!(
      !ninja.contains(&standalone.display().to_string()),
      "standalone moc cc must be suppressed:\n{ninja}"
    );
    assert!(
      !ninja.contains(&standalone_obj.display().to_string()),
      "standalone moc obj must be absent:\n{ninja}"
    );
    assert!(
      ninja.contains(&format!(
        "build {}: qt_moc_qthdr {}",
        header_inline.display(),
        project_canon.join("src/widget.h").display()
      )),
      "missing header inline edge:\n{ninja}"
    );
    assert!(
      ninja.contains(&format!(
        "build {}: qt_moc_qthdr {}",
        inline_moc.display(),
        project_canon.join("src/widget.cpp").display()
      )),
      "missing source inline edge:\n{ninja}"
    );
    let lines: Vec<&str> = ninja.lines().collect();
    let edge_index = lines
      .iter()
      .position(|line| line.contains("src/widget.cpp") && line.contains(": cxx_compile"))
      .expect("source compile edge");
    assert!(
      lines[edge_index].contains(&format!(" | {} {}", header_inline.display(), inline_moc.display())),
      "unexpected implicit deps: {}",
      lines[edge_index]
    );
    let include_line = lines.get(edge_index + 1).expect("includes override");
    let include_flag = format!("-I{}", moc_dir.display());
    assert_eq!(include_line.matches(&include_flag).count(), 1, "{include_line}");
  }

  #[test]
  #[cfg(unix)]
  fn qt_targets_compile_with_single_fpic_flag_for_sources_and_generated_moc() {
    let tmp = TempDir::new("qt-fpic");
    let project = tmp.path().join("project");
    let tools = tmp.path().join("tools");
    fs::create_dir_all(&tools).expect("create tools dir");
    for tool in ["moc", "uic", "rcc"] {
      write_file_with_mode(&tools.join(tool), "#!/bin/sh\nexit 0\n", 0o755);
    }
    let fake = tmp.path().join("fake-pkgconf");
    write_file_with_mode(
      &fake,
      &format!(
        "#!/bin/sh\ncase \"$1\" in\n  --variable=*) echo '{}'; exit 0 ;;\n  *) exit 0 ;;\nesac\n",
        tools.display()
      ),
      0o755,
    );
    write_file(
      &project.join("Jekt.toml"),
      r#"[package]
name = "qtfpic"
version = "0.1.0"
std = "c++17"
c-std = "c17"

[qt]
enabled = true
version = "5"
modules = ["Core"]
"#,
    );
    write_file(&project.join("src/widget.h"), "class Widget { Q_OBJECT };\n");
    write_file(
      &project.join("src/widget.cpp"),
      "#include \"widget.h\"\nint widget() { return 1; }\n",
    );
    write_file(&project.join("src/main.cpp"), "int main() { return 0; }\n");
    write_file(&project.join("resources/app.qrc"), "<RCC></RCC>\n");
    let mut cfg = test_cfg("dev");
    cfg.pkgconf_bin = fake.to_string_lossy().into_owned();
    let generated = generate_with_cfg(&project, &cfg).expect("generate Qt PIC project");
    let ninja = fs::read_to_string(&generated.ninja_path).expect("read build.ninja");
    let cflags_line = ninja.lines().find(|line| line.starts_with("cflags = ")).expect("cflags line");
    let cxxflags_line = ninja.lines().find(|line| line.starts_with("cxxflags = ")).expect("cxxflags line");
    assert_eq!(cflags_line.matches("-fPIC").count(), 1, "{cflags_line}");
    assert_eq!(cxxflags_line.matches("-fPIC").count(), 1, "{cxxflags_line}");
    let project_canon = fs::canonicalize(&project).expect("canonical project");
    let moc_obj = project_canon.join("target/dev/obj/qtfpic/qt_moc/moc_src_widget.o");
    let qrc_obj = project_canon.join("target/dev/obj/qtfpic/qt_rcc/qrc_resources_app.o");
    assert!(
      ninja
        .lines()
        .any(|line| line.contains(&moc_obj.display().to_string()) && line.contains(": cxx_compile")),
      "missing generated moc compile edge:\n{ninja}"
    );
    assert!(
      ninja
        .lines()
        .any(|line| line.contains(&qrc_obj.display().to_string()) && line.contains(": cxx_compile")),
      "missing generated qrc compile edge:\n{ninja}"
    );

    let shared = tmp.path().join("shared");
    write_file(
      &shared.join("Jekt.toml"),
      r#"[package]
name = "qtfpic_shared"
version = "0.1.0"
std = "c++17"
c-std = "c17"

[lib]
kind = "shared"

[qt]
enabled = true
version = "5"
modules = ["Core"]

[build]
cxxflags = ["-fPIE", "-fPIC"]
"#,
    );
    write_file(&shared.join("src/lib.h"), "class Lib { Q_OBJECT };\n");
    write_file(&shared.join("src/lib.cpp"), "#include \"lib.h\"\nint lib() { return 1; }\n");
    let shared_generated = generate_with_cfg(&shared, &cfg).expect("generate shared Qt PIC project");
    let shared_ninja = fs::read_to_string(&shared_generated.ninja_path).expect("read shared build.ninja");
    let shared_cxxflags = shared_ninja.lines().find(|line| line.starts_with("cxxflags = ")).expect("shared cxxflags line");
    assert_eq!(shared_cxxflags.matches("-fPIC").count(), 1, "{shared_cxxflags}");
    if let (Some(pie), Some(pic)) = (shared_cxxflags.find("-fPIE"), shared_cxxflags.rfind("-fPIC")) {
      assert!(pic > pie, "-fPIC should follow -fPIE: {shared_cxxflags}");
    }
  }

  #[test]
  fn partial_release_profile_preserves_o3_and_ndebug() {
    let tmp = TempDir::new("profile-partial");
    write_file(
      &tmp.path().join("Jekt.toml"),
      &minimal_manifest("[profile.release]\nlto = true\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\n"),
    );
    let project = generate_with_cfg(tmp.path(), &test_cfg("release")).expect("generate partial release profile");
    let ninja = fs::read_to_string(project.ninja_path).expect("read build.ninja");
    let cxxflags = ninja.lines().find(|line| line.starts_with("cxxflags = ")).expect("cxxflags line");
    let defines = ninja.lines().find(|line| line.starts_with("defines = ")).expect("defines line");
    assert!(cxxflags.contains("-O3"), "expected inherited -O3: {cxxflags}");
    assert!(!cxxflags.contains("-g"), "release must not add -g: {cxxflags}");
    assert!(defines.contains("-DNDEBUG"), "expected inherited -DNDEBUG: {defines}");
  }

  #[test]
  fn explicit_empty_profile_defines_override_ndebug() {
    let tmp = TempDir::new("profile-defines");
    let manifest = minimal_manifest(
      "[profile.release]\ndefines = []\nopt-level = 0\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\n",
    );
    write_file(&tmp.path().join("Jekt.toml"), &manifest);
    let project = generate_with_cfg(tmp.path(), &test_cfg("release")).expect("generate explicit empty defines");
    let ninja = fs::read_to_string(project.ninja_path).expect("read build.ninja");
    let cxxflags = ninja.lines().find(|line| line.starts_with("cxxflags = ")).expect("cxxflags line");
    let defines = ninja.lines().find(|line| line.starts_with("defines = ")).expect("defines line");
    assert!(cxxflags.contains("-O0"), "expected explicit -O0: {cxxflags}");
    assert!(defines.trim() == "defines =", "expected no defines: {defines}");
  }
}
