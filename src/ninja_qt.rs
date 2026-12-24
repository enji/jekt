use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::ninja::escape_ninja;
use crate::pkgconf::QtToolchain;
use crate::scanner::ProjectFiles;

pub(crate) struct QtRuleSpec<'a> {
  pub(crate) prefix: &'a str,
  pub(crate) moc: &'a Path,
  pub(crate) uic: &'a Path,
  pub(crate) rcc: &'a Path,
}

pub(crate) fn emit_qt_rules(out: &mut String, spec: &QtRuleSpec<'_>) {
  let prefix = spec.prefix;
  out.push_str(&format!("rule qt_moc_{prefix}\n"));
  out.push_str(&format!(
    "  command = {} $defines $includes $in -o $out\n",
    escape_ninja(&spec.moc.display().to_string())
  ));
  out.push_str("  description = MOC $out\n\n");

  out.push_str(&format!("rule qt_uic_{prefix}\n"));
  out.push_str(&format!(
    "  command = {} $in -o $out\n",
    escape_ninja(&spec.uic.display().to_string())
  ));
  out.push_str("  description = UIC $out\n\n");

  out.push_str(&format!("rule qt_rcc_{prefix}\n"));
  out.push_str(&format!(
    "  command = {} $in -o $out\n",
    escape_ninja(&spec.rcc.display().to_string())
  ));
  out.push_str("  description = RCC $out\n\n");
}

#[derive(Default)]
pub(crate) struct QtNinjaArtifacts {
  pub(crate) ui_order_dep: String,
  pub(crate) extra_qt_objs: Vec<PathBuf>,
  pub(crate) inline_moc_info: BTreeMap<PathBuf, (Vec<PathBuf>, PathBuf)>,
}

pub(crate) struct QtEdgeInput<'a> {
  pub(crate) prefix: &'a str,
  pub(crate) project_dir: &'a Path,
  pub(crate) qt_gen_dir: &'a Path,
  pub(crate) qt_ui_out_dir: &'a Path,
  pub(crate) obj_dir: &'a Path,
  pub(crate) qt_tools: Option<&'a QtToolchain>,
  pub(crate) files: &'a ProjectFiles,
  pub(crate) bin_entry_set: &'a HashSet<PathBuf>,
}

fn flat_id(path: &Path, project_dir: &Path) -> String {
  let rel = path.strip_prefix(project_dir).unwrap_or(path);
  rel.with_extension("").display().to_string().replace(['/', '\\', '-'], "_")
}

pub(crate) fn emit_qt_edges(out: &mut String, input: &QtEdgeInput<'_>) -> Result<QtNinjaArtifacts, String> {
  let header_moc_plan = crate::qt::plan_header_moc_inlines(
    input.project_dir,
    &input.files.moc_headers,
    &input.files.moc_header_includes,
    input.bin_entry_set,
    &input.files.example_sources,
    &input.files.test_sources,
  )?;
  for warning in &header_moc_plan.warnings {
    eprintln!("{warning}");
  }
  if input.qt_tools.is_none() {
    return Ok(QtNinjaArtifacts::default());
  }

  let prefix = input.prefix;
  let mut generated_ui_headers: Vec<PathBuf> = Vec::new();
  let mut extra_qt_objs: Vec<PathBuf> = Vec::new();
  let mut inline_moc_info: BTreeMap<PathBuf, (Vec<PathBuf>, PathBuf)> = BTreeMap::new();

  for ui in &input.files.ui_files {
    let stem = ui.file_stem().and_then(|s| s.to_str()).unwrap_or("form");
    let out_h = input.qt_ui_out_dir.join(format!("ui_{stem}.h"));
    out.push_str(&format!(
      "build {}: qt_uic_{prefix} {}\n",
      escape_ninja(&out_h.display().to_string()),
      escape_ninja(&ui.display().to_string())
    ));
    generated_ui_headers.push(out_h);
  }

  let ui_order_dep = if generated_ui_headers.is_empty() {
    String::new()
  } else {
    let list: Vec<String> = generated_ui_headers.iter().map(|p| escape_ninja(&p.display().to_string())).collect();
    format!(" || {}", list.join(" "))
  };

  for hdr in &input.files.moc_headers {
    if header_moc_plan.suppressed_headers.contains(hdr) {
      continue;
    }
    let flat = flat_id(hdr, input.project_dir);
    let moc_cc = input.qt_gen_dir.join("moc").join(format!("moc_{flat}.cc"));
    let moc_obj = input.obj_dir.join("qt_moc").join(format!("moc_{flat}.o"));

    out.push_str(&format!(
      "build {}: qt_moc_{prefix} {}\n",
      escape_ninja(&moc_cc.display().to_string()),
      escape_ninja(&hdr.display().to_string())
    ));
    out.push_str(&format!(
      "build {}: cxx_compile {}{ui_order_dep}\n",
      escape_ninja(&moc_obj.display().to_string()),
      escape_ninja(&moc_cc.display().to_string())
    ));
    extra_qt_objs.push(moc_obj);
  }

  for (src, included) in &input.files.moc_inline {
    let flat = flat_id(src, input.project_dir);
    let moc_dir = input.qt_gen_dir.join("moc_inline").join(&flat);
    let moc_out = moc_dir.join(included.as_str());
    out.push_str(&format!(
      "build {}: qt_moc_{prefix} {}\n",
      escape_ninja(&moc_out.display().to_string()),
      escape_ninja(&src.display().to_string())
    ));
    let key = fs::canonicalize(src).unwrap_or_else(|_| src.clone());
    let entry = inline_moc_info.entry(key).or_insert_with(|| (Vec::new(), moc_dir.clone()));
    entry.0.push(moc_out);
  }

  for assignment in &header_moc_plan.assignments {
    let flat = flat_id(&assignment.source, input.project_dir);
    let moc_dir = input.qt_gen_dir.join("moc_inline").join(&flat);
    let moc_out = moc_dir.join(&assignment.include);
    out.push_str(&format!(
      "build {}: qt_moc_{prefix} {}\n",
      escape_ninja(&moc_out.display().to_string()),
      escape_ninja(&assignment.header.display().to_string())
    ));
    let key = fs::canonicalize(&assignment.source).unwrap_or_else(|_| assignment.source.clone());
    let entry = inline_moc_info.entry(key).or_insert_with(|| (Vec::new(), moc_dir.clone()));
    entry.0.push(moc_out);
  }

  for qrc in &input.files.qrc_files {
    let flat = flat_id(qrc, input.project_dir);
    let qrc_cc = input.qt_gen_dir.join("rcc").join(format!("qrc_{flat}.cc"));
    let qrc_obj = input.obj_dir.join("qt_rcc").join(format!("qrc_{flat}.o"));

    out.push_str(&format!(
      "build {}: qt_rcc_{prefix} {}\n",
      escape_ninja(&qrc_cc.display().to_string()),
      escape_ninja(&qrc.display().to_string())
    ));
    out.push_str(&format!(
      "build {}: cxx_compile {}{ui_order_dep}\n",
      escape_ninja(&qrc_obj.display().to_string()),
      escape_ninja(&qrc_cc.display().to_string())
    ));
    extra_qt_objs.push(qrc_obj);
  }

  if !input.files.ui_files.is_empty()
    || !input.files.moc_headers.is_empty()
    || !input.files.moc_inline.is_empty()
    || !input.files.qrc_files.is_empty()
  {
    out.push('\n');
  }

  Ok(QtNinjaArtifacts {
    ui_order_dep,
    extra_qt_objs,
    inline_moc_info,
  })
}
