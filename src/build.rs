//! Rebuild the diagnostic catalogue and Markdown indexes from the compiler
//! XLIFF localizations.  Used by maintainers, not by the repair workflow.

use crate::catalogue::{self, Family};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const DIAGNOSTIC_GROUPS: &[&str] = &[
    "300", "514", "516", "518", "519", "520", "524", "525", "526", "527", "528", "529", "530",
    "533", "534", "536", "538", "539", "540", "541", "543", "544", "550", "551", "560", "602",
    "603",
];
const SKIP: &[&str] = &["519.3", "519.4", "542.1", "542.2", "542.3"];
const GROUP_LABELS: &[(&str, &str)] = &[
    ("300", "General errors and warnings"),
    ("514", "Operators and control expressions"),
    ("516", "Compiler environment / fatal errors"),
    ("518", "Pointers, constants and form diagnostics"),
    ("519", "General compilation diagnostics"),
    ("520", "Declaration and token diagnostics"),
    ("524", "Command parameter diagnostics"),
    ("525", "Plug-in resolution errors"),
    ("526", "Parenthesis and brace balance"),
    ("527", "Type and expression diagnostics"),
    ("528", "Method and variable size limits"),
    ("529", "Arrays, methods, components and thread safety"),
    ("530", "Command and function argument diagnostics"),
    ("533", "Implicit typing assumptions"),
    ("534", "Parameter typing and value diagnostics"),
    ("536", "Explicit declaration diagnostics"),
    ("538", "Build diagnostics"),
    ("539", "4D Volume Desktop packaging"),
    ("540", "Error file / symbol / typing file naming"),
    ("541", "Remedies for file naming errors"),
    ("543", "Windows ANSI resources"),
    ("544", "Windows ANSI font resources"),
    ("550", "Object syntax checker"),
    ("551", "Deprecation warnings"),
    ("560", "Parser diagnostics"),
    ("602", "4D Volume Desktop errors"),
    ("603", "4D Volume Desktop remedies"),
];
const DEFAULT_FAMILY: &[(&str, &str)] = &[
    ("300", "name-collision"),
    ("514", "operator-type"),
    ("516", "build-environment"),
    ("518", "pointer"),
    ("519", "general-syntax"),
    ("520", "missing-token"),
    ("524", "command-params"),
    ("525", "plugin"),
    ("526", "missing-token"),
    ("527", "expression-type"),
    ("528", "method-size"),
    ("529", "array"),
    ("530", "command-params"),
    ("533", "implicit-cast"),
    ("534", "command-params"),
    ("536", "missing-declaration"),
    ("538", "build-environment"),
    ("539", "build-environment"),
    ("540", "build-environment"),
    ("541", "build-environment"),
    ("543", "build-environment"),
    ("544", "build-environment"),
    ("550", "object-syntax"),
    ("551", "deprecated"),
    ("560", "general-syntax"),
    ("602", "build-environment"),
    ("603", "build-environment"),
];

#[derive(Debug, Clone)]
struct Unit {
    source: String,
    target: String,
}

#[derive(Serialize)]
struct OutputSource {
    xliff_version: String,
    xlf_files: Vec<String>,
    locales: Vec<String>,
    description: String,
}

#[derive(Serialize)]
struct OutputMessage {
    id: String,
    group: String,
    en: String,
    localizations: HashMap<String, String>,
    family: String,
    family_label: String,
    group_label: String,
}

#[derive(Deserialize)]
struct FamiliesFile {
    families: HashMap<String, Family>,
}

#[derive(Serialize)]
struct OutputCatalogue {
    source: OutputSource,
    family_definitions: HashMap<String, Family>,
    messages: Vec<OutputMessage>,
}

fn locale_from_path(path: &Path) -> String {
    if let Some(parent) = path.parent() {
        if let Some(name) = parent.file_name().and_then(|n| n.to_str()) {
            if let Some(stripped) = name.strip_suffix(".lproj") {
                return stripped.to_string();
            }
        }
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    if let Some(suffix) = stem.strip_prefix("4dcompiler") {
        if !suffix.is_empty() {
            return suffix.to_string();
        }
    }
    "und".to_string()
}

fn read_xlf(path: &Path) -> Result<(String, HashMap<String, Unit>), String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(&text, options)
        .map_err(|e| format!("cannot parse {}: {e}", path.display()))?;
    let mut entries = HashMap::new();
    for group in doc.descendants().filter(|n| n.has_tag_name("group")) {
        let group_id = group.attribute("id").unwrap_or("");
        if !DIAGNOSTIC_GROUPS.contains(&group_id) {
            continue;
        }
        for unit in group.children().filter(|n| n.has_tag_name("trans-unit")) {
            let unit_id = unit.attribute("id").unwrap_or("");
            let id = format!("{group_id}.{unit_id}");
            if SKIP.contains(&id.as_str()) {
                continue;
            }
            let source = unit
                .children()
                .find(|n| n.has_tag_name("source"))
                .and_then(|n| n.text())
                .unwrap_or("")
                .to_string();
            let target = unit
                .children()
                .find(|n| n.has_tag_name("target"))
                .and_then(|n| n.text())
                .unwrap_or("")
                .to_string();
            entries.insert(id, Unit { source, target });
        }
    }
    Ok((
        doc.root_element()
            .attribute("version")
            .unwrap_or("")
            .to_string(),
        entries,
    ))
}

pub fn discover_xlf(resources: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let dir =
        fs::read_dir(resources).map_err(|e| format!("cannot read {}: {e}", resources.display()))?;
    for entry in dir {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let is_lproj = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".lproj"));
        if !is_lproj {
            continue;
        }
        let inner = fs::read_dir(&path).map_err(|e| e.to_string())?;
        for child in inner {
            let child = child.map_err(|e| e.to_string())?;
            let file = child.path();
            if file.is_file()
                && file
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("4DCompiler") && n.ends_with(".xlf"))
            {
                paths.push(file);
            }
        }
    }
    paths.sort();
    Ok(paths)
}

fn group_label(group: &str) -> String {
    GROUP_LABELS
        .iter()
        .find(|(id, _)| *id == group)
        .map(|(_, label)| label.to_string())
        .unwrap_or_else(|| group.to_string())
}

fn default_family(group: &str) -> &str {
    DEFAULT_FAMILY
        .iter()
        .find(|(id, _)| *id == group)
        .map(|(_, family)| *family)
        .unwrap_or("general-syntax")
}

pub fn run(
    paths: Vec<PathBuf>,
    families_path: &Path,
    out: &Path,
    index_dir: Option<&Path>,
) -> Result<(usize, Vec<String>), String> {
    let families_text = fs::read_to_string(families_path)
        .map_err(|e| format!("cannot read {}: {e}", families_path.display()))?;
    let families_file: FamiliesFile = serde_json::from_str(&families_text)
        .map_err(|e| format!("cannot parse {}: {e}", families_path.display()))?;
    let families = families_file.families;
    let current = catalogue::load();
    let family_by_id: HashMap<&str, &str> = current
        .messages
        .iter()
        .map(|message| (message.id.as_str(), message.family.as_str()))
        .collect();

    let mut by_locale: HashMap<String, HashMap<String, Unit>> = HashMap::new();
    let mut all_ids: HashSet<String> = HashSet::new();
    let mut xliff_version = String::new();
    for path in &paths {
        let locale = locale_from_path(path);
        let (version, entries) = read_xlf(path)?;
        if xliff_version.is_empty() {
            xliff_version = version;
        }
        all_ids.extend(entries.keys().cloned());
        by_locale.insert(locale, entries);
    }
    if !by_locale.contains_key("en") {
        return Err("an English 4DCompilerEN.xlf is required as the source text".to_string());
    }

    let canonical = &by_locale["en"];
    let mut ids: Vec<String> = all_ids.into_iter().collect();
    ids.sort_by_key(|id| {
        let (group, unit) = id.split_once('.').unwrap_or((id.as_str(), "0"));
        (
            group.parse::<u32>().unwrap_or(u32::MAX),
            unit.parse::<u32>().unwrap_or(u32::MAX),
        )
    });

    let mut messages = Vec::new();
    for id in ids {
        let (group, _unit) = id.split_once('.').unwrap_or((id.as_str(), "0"));
        let group = group.to_string();
        let family = family_by_id
            .get(id.as_str())
            .copied()
            .unwrap_or_else(|| default_family(&group))
            .to_string();
        let family_label = families
            .get(&family)
            .map(|f| f.label.clone())
            .unwrap_or_else(|| family.clone());
        let source = canonical
            .get(&id)
            .map(|u| u.source.clone())
            .or_else(|| {
                by_locale
                    .values()
                    .find_map(|units| units.get(&id).map(|u| u.source.clone()))
            })
            .unwrap_or_default();
        let group_label_value = group_label(&group);
        let mut localizations = HashMap::new();
        for (locale, units) in &by_locale {
            if let Some(unit) = units.get(&id) {
                if !unit.target.is_empty() {
                    localizations.insert(locale.clone(), unit.target.clone());
                }
            }
        }
        messages.push(OutputMessage {
            id,
            group,
            en: source,
            localizations,
            family,
            family_label,
            group_label: group_label_value,
        });
    }

    let mut locales: Vec<String> = by_locale.keys().cloned().collect();
    locales.sort();
    let output = OutputCatalogue {
        source: OutputSource {
            xliff_version,
            xlf_files: paths
                .iter()
                .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_string))
                .collect(),
            locales: locales.clone(),
            description: "4D Compiler diagnostic messages; English <source> plus every available localized <target>.".into(),
        },
        family_definitions: families,
        messages,
    };

    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(&output).map_err(|e| e.to_string())? + "\n";
    fs::write(out, text).map_err(|e| format!("cannot write {}: {e}", out.display()))?;

    let directory = index_dir.unwrap_or_else(|| out.parent().unwrap_or_else(|| Path::new(".")));
    fs::create_dir_all(directory)
        .map_err(|e| format!("cannot create {}: {e}", directory.display()))?;
    write_index(&output, directory, None)?;
    for locale in &locales {
        if locale != "en" {
            write_index(&output, directory, Some(locale))?;
        }
    }
    Ok((output.messages.len(), locales))
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

fn write_index(
    output: &OutputCatalogue,
    directory: &Path,
    locale: Option<&str>,
) -> Result<(), String> {
    let path = match locale {
        Some(locale) => directory.join(format!("message-index-{locale}.md")),
        None => directory.join("message-index.md"),
    };
    let title = locale
        .map(|l| format!("Compiler message index — {l}"))
        .unwrap_or_else(|| "Compiler message index".to_string());
    let heading = locale
        .map(|l| format!("Message ({l})"))
        .unwrap_or_else(|| "Message (English source)".to_string());
    let mut lines = vec![
        format!("# {title}"),
        String::new(),
        "Generated from `messages.json`. IDs are `<group>.<unit>`. Use `4dcompile-errors lookup --id <id>` for the repair procedure. Texts are the compiler's XLIFF templates; placeholders such as `^0` are filled in by 4D at runtime.".to_string(),
        String::new(),
    ];

    let mut by_family: HashMap<&str, Vec<&OutputMessage>> = HashMap::new();
    for message in &output.messages {
        by_family
            .entry(message.family.as_str())
            .or_default()
            .push(message);
    }
    let mut family_ids: Vec<&str> = by_family.keys().copied().collect();
    family_ids.sort();
    for family_id in family_ids {
        let messages = &by_family[family_id];
        let label = output
            .family_definitions
            .get(family_id)
            .map(|f| f.label.as_str())
            .unwrap_or(family_id);
        lines.push(format!("## {label} ({family_id})"));
        lines.push(String::new());
        lines.push("See [fix-guides.md](fix-guides.md) for the repair procedure.".into());
        lines.push(String::new());
        if let Some(locale) = locale {
            lines.push(format!("| ID | {heading} | English source |"));
            lines.push("|---|---|---|".into());
            for message in messages {
                let localized = message
                    .localizations
                    .get(locale)
                    .map(String::as_str)
                    .unwrap_or(&message.en);
                let fallback = if message.localizations.contains_key(locale) {
                    ""
                } else {
                    " *(English fallback)*"
                };
                lines.push(format!(
                    "| {} | {}{} | {} |",
                    message.id,
                    cell(localized),
                    fallback,
                    cell(&message.en)
                ));
            }
        } else {
            lines.push("| ID | Message |".into());
            lines.push("|---|---|".into());
            for message in messages {
                lines.push(format!("| {} | {} |", message.id, cell(&message.en)));
            }
        }
        lines.push(String::new());
    }
    fs::write(&path, lines.join("\n") + "\n")
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}
