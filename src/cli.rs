use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Parser, Debug)]
#[command(
  name = "jekt",
  version,
  about = "A Cargo-like C++ and C build system backed by pkgconf and Ninja"
)]
pub(crate) struct Cli {
  #[command(subcommand)]
  pub(crate) command: Commands,
}

#[derive(Subcommand, Debug)]
pub(crate) enum Commands {
  /// Create a new Jekt project in a new directory
  New(NewArgs),
  /// Initialize a Jekt project in the current directory
  Init(InitArgs),
  /// Compile the current project
  Build(BuildArgs),
  /// Build and run a binary or example target of the current project
  Run(RunArgs),
  /// Build and run all tests under tests/
  Test(CommonArgsOnly),
  /// Generate build.ninja and compile_commands.json without building
  Generate(CommonArgsOnly),
  /// Install built binaries, libraries, headers, and .pc files
  Install(InstallArgs),
  /// Remove build artifacts from target/
  Clean(CleanArgs),
  /// Remove previously installed files from an install prefix
  Uninstall(UninstallArgs),
  /// List packages known to pkgconf
  PkgList(PkgListArgs),
  /// Search packages known to pkgconf
  PkgSearch(PkgSearchArgs),
  /// Show details for a pkgconf package
  PkgInfo(PkgInfoArgs),
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProjectTemplate {
  /// C++ executable application (default)
  Bin,
  /// C++ library with pkg-config (.pc) export
  Lib,
  /// Header-only C++ library
  HeaderOnly,
  /// Qt Widgets C++ desktop application
  Qt,
  /// Pure C executable application
  CBin,
  /// Pure C library with pkg-config (.pc) export
  CLib,
  /// Hybrid C core library with a C++ application entry point
  Mixed,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct ScaffoldOpts {
  /// Project template to generate
  #[arg(short, long, value_enum)]
  pub(crate) template: Option<ProjectTemplate>,
  /// Shortcut for creating a library project
  #[arg(long, conflicts_with = "header_only")]
  pub(crate) lib: bool,
  /// Shortcut for creating a header-only C++ library project
  #[arg(long, conflicts_with = "lib")]
  pub(crate) header_only: bool,
  /// Enable Qt Widgets configuration
  #[arg(long)]
  pub(crate) qt: bool,
  /// Shortcut for creating a pure C project
  #[arg(long)]
  pub(crate) c: bool,
  /// C++ language standard (e.g., c++20, c++23)
  #[arg(long, default_value = "c++23")]
  pub(crate) std: String,
  /// C language standard (e.g., c11, c17, c23)
  #[arg(long, default_value = "c17")]
  pub(crate) c_std: String,
}

impl ScaffoldOpts {
  pub(crate) fn resolve_template(&self) -> ProjectTemplate {
    if let Some(tpl) = self.template {
      return tpl;
    }
    if self.header_only {
      ProjectTemplate::HeaderOnly
    } else if self.lib && self.c {
      ProjectTemplate::CLib
    } else if self.lib {
      ProjectTemplate::Lib
    } else if self.c {
      ProjectTemplate::CBin
    } else if self.qt {
      ProjectTemplate::Qt
    } else {
      ProjectTemplate::Bin
    }
  }
}

#[derive(Args, Debug, Clone)]
pub(crate) struct NewArgs {
  /// Project directory and package name
  pub(crate) name: String,
  #[command(flatten)]
  pub(crate) scaffold: ScaffoldOpts,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct InitArgs {
  /// Package name (defaults to current directory name)
  #[arg(long)]
  pub(crate) name: Option<String>,
  /// Overwrite existing files if present
  #[arg(long)]
  pub(crate) force: bool,
  #[command(flatten)]
  pub(crate) scaffold: ScaffoldOpts,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct CommonBuildOpts {
  /// Build artifacts in release mode, with optimizations
  #[arg(long)]
  pub(crate) release: bool,
  /// Build artifacts with the specified profile
  #[arg(long)]
  pub(crate) profile: Option<String>,
  /// Comma-separated list of features to activate
  #[arg(long, value_delimiter = ',')]
  pub(crate) features: Vec<String>,
  /// Do not activate the `default` feature
  #[arg(long)]
  pub(crate) no_default_features: bool,
  /// Force regeneration of build.ninja and compile_commands.json
  #[arg(long)]
  pub(crate) force: bool,
  /// Path or name of the pkgconf executable
  #[arg(long, default_value = "pkgconf")]
  pub(crate) pkgconf: String,
  /// Path or name of the C compiler (overrides Jekt.toml and $CC)
  #[arg(long)]
  pub(crate) cc: Option<String>,
  /// Path or name of the C++ compiler (overrides Jekt.toml and $CXX)
  #[arg(long)]
  pub(crate) cxx: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct CommonArgsOnly {
  #[command(flatten)]
  pub(crate) common: CommonBuildOpts,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct CleanArgs {
  /// Clean only the release target directory
  #[arg(long, conflicts_with = "profile")]
  pub(crate) release: bool,
  /// Clean only the specified profile target directory
  #[arg(long, conflicts_with = "release")]
  pub(crate) profile: Option<String>,
  /// Print planned removals without deleting files
  #[arg(long)]
  pub(crate) dry_run: bool,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct PkgListArgs {
  /// Path or name of the pkgconf executable
  #[arg(long)]
  pub(crate) pkgconf: Option<String>,
  /// Additional pkgconf search path (repeatable)
  #[arg(long = "with-path")]
  pub(crate) with_path: Vec<PathBuf>,
  /// Print only package names
  #[arg(long)]
  pub(crate) names_only: bool,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct PkgSearchArgs {
  /// Case-insensitive name/description substring to search for
  pub(crate) query: String,
  /// Path or name of the pkgconf executable
  #[arg(long)]
  pub(crate) pkgconf: Option<String>,
  /// Additional pkgconf search path (repeatable)
  #[arg(long = "with-path")]
  pub(crate) with_path: Vec<PathBuf>,
  /// Print only package names
  #[arg(long)]
  pub(crate) names_only: bool,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct PkgInfoArgs {
  /// Package name to inspect
  pub(crate) name: String,
  /// Path or name of the pkgconf executable
  #[arg(long)]
  pub(crate) pkgconf: Option<String>,
  /// Additional pkgconf search path (repeatable)
  #[arg(long = "with-path")]
  pub(crate) with_path: Vec<PathBuf>,
  /// Query static link flags
  #[arg(long = "static")]
  pub(crate) is_static: bool,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct UninstallArgs {
  /// Installation prefix (defaults to $HOME/.jekt)
  #[arg(long)]
  pub(crate) prefix: Option<PathBuf>,
  /// Staging directory prepended to the install prefix
  #[arg(long)]
  pub(crate) destdir: Option<PathBuf>,
  /// Uninstall only the specified binary target
  #[arg(long)]
  pub(crate) bin: Option<String>,
  /// Print planned removals without deleting files
  #[arg(long)]
  pub(crate) dry_run: bool,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct InstallArgs {
  #[command(flatten)]
  pub(crate) common: CommonBuildOpts,
  /// Installation prefix (defaults to $HOME/.jekt)
  #[arg(long)]
  pub(crate) prefix: Option<PathBuf>,
  /// Staging directory prepended to the install prefix
  #[arg(long)]
  pub(crate) destdir: Option<PathBuf>,
  /// Install only the specified binary target
  #[arg(long)]
  pub(crate) bin: Option<String>,
  /// Print planned install actions without writing files or building
  #[arg(long)]
  pub(crate) dry_run: bool,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct BuildArgs {
  #[command(flatten)]
  pub(crate) common: CommonBuildOpts,
  /// Build only the specified example target
  #[arg(long, conflicts_with = "examples")]
  pub(crate) example: Option<String>,
  /// Build all example targets under examples/
  #[arg(long, conflicts_with = "example")]
  pub(crate) examples: bool,
}

#[derive(Args, Debug, Clone)]
pub(crate) struct RunArgs {
  #[command(flatten)]
  pub(crate) common: CommonBuildOpts,
  /// Name of the binary target to run
  #[arg(long, conflicts_with = "example")]
  pub(crate) bin: Option<String>,
  /// Name of the example target to run
  #[arg(long, conflicts_with = "bin")]
  pub(crate) example: Option<String>,
  /// Arguments passed to the executed binary
  #[arg(last = true)]
  pub(crate) args: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedBuildConfig {
  pub(crate) profile: String,
  pub(crate) features: Vec<String>,
  pub(crate) no_default_features: bool,
  pub(crate) force_regen: bool,
  pub(crate) pkgconf_bin: String,
  pub(crate) cli_cc: Option<String>,
  pub(crate) cli_cxx: Option<String>,
}

impl ResolvedBuildConfig {
  pub(crate) fn from_opts_with_default_profile(opts: &CommonBuildOpts, default_profile: &str) -> Self {
    let profile = if opts.release {
      "release".to_string()
    } else {
      opts.profile.clone().unwrap_or_else(|| default_profile.to_string())
    };

    Self {
      profile,
      features: opts.features.clone(),
      no_default_features: opts.no_default_features,
      force_regen: opts.force,
      pkgconf_bin: opts.pkgconf.clone(),
      cli_cc: opts.cc.clone(),
      cli_cxx: opts.cxx.clone(),
    }
  }
}

impl From<&CommonBuildOpts> for ResolvedBuildConfig {
  fn from(opts: &CommonBuildOpts) -> Self {
    Self::from_opts_with_default_profile(opts, "dev")
  }
}
