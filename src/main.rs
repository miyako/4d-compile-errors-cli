//! 4dcompile-errors -- look up 4D compiler diagnostics and inspect the
//! failing statement.  Read-only: this tool never edits project files.

mod build;
mod catalogue;
mod context;

use catalogue::{Catalogue, Family, Message};
use clap::{Args, Parser, Subcommand};
use regex::Regex;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::LazyLock;

#[derive(Parser)]
#[command(
    name = "4dcompile-errors",
    version,
    about = "Look up 4D compiler diagnostics and inspect the failing statement"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Find a diagnostic by id, group, family or localized message text.
    Lookup(LookupArgs),
    /// Show the logical statement around a reported line.
    Context(ContextArgs),
    /// Rebuild the catalogue from the 4D compiler XLIFF localizations.
    BuildCatalogue(BuildArgs),
}

#[derive(Args)]
struct LookupArgs {
    /// Exact message id, e.g. 527.5
    #[arg(long)]
    id: Option<String>,
    /// Message text in any available localization
    #[arg(long)]
    message: Option<String>,
    /// Message group, e.g. 550
    #[arg(long)]
    group: Option<String>,
    /// Family id, e.g. parameter-type
    #[arg(long)]
    family: Option<String>,
    /// List matching ids instead of full repair details
    #[arg(long)]
    list: bool,
    /// List family ids and labels
    #[arg(long)]
    list_families: bool,
    /// Show only this localization (e.g. fr, ja)
    #[arg(long)]
    lang: Option<String>,
    /// Emit JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct ContextArgs {
    /// Source file
    file: PathBuf,
    /// 1-based reported line
    line: usize,
    /// Emit JSON
    #[arg(long)]
    json: bool,
    /// Extra source lines to show around the statement
    #[arg(long, default_value_t = 0)]
    radius: usize,
}

#[derive(Args)]
struct BuildArgs {
    /// Resources directory containing *.lproj/4DCompiler*.xlf
    #[arg(long)]
    resources: Option<PathBuf>,
    /// XLIFF file; may be repeated
    #[arg(long = "xlf")]
    xlf: Vec<PathBuf>,
    /// Output messages.json path
    #[arg(long, default_value = "data/messages.json")]
    out: PathBuf,
    /// Family definitions source
    #[arg(long, default_value = "data/families.json")]
    families: PathBuf,
    /// Directory for the generated Markdown indexes (default: next to --out)
    #[arg(long)]
    index_dir: Option<PathBuf>,
}

fn norm(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

static PLACEHOLDERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\^(?:\d+)|~\{[^}]+\}|~[A-Za-z0-9_]+|\{[A-Za-z0-9_]+\}").unwrap());

fn template_regex(template: &str) -> Option<Regex> {
    let text = template;
    let mut out = String::from("^");
    let mut pos = 0usize;
    for m in PLACEHOLDERS.find_iter(text) {
        out.push_str(&regex::escape(&text[pos..m.start()]));
        out.push_str(".*?");
        pos = m.end();
    }
    out.push_str(&regex::escape(&text[pos..]));
    out.push('$');
    regex::RegexBuilder::new(&out)
        .case_insensitive(true)
        .build()
        .ok()
}

fn matches_actual(actual: &str, template: &str) -> bool {
    let actual = norm(actual);
    if actual.is_empty() || template.is_empty() {
        return false;
    }
    if actual == norm(template) {
        return true;
    }
    if let Some(re) = template_regex(&norm(template)) {
        if re.is_match(&actual) {
            return true;
        }
    }
    let t = norm(template);
    if t.contains(&actual) || actual.contains(&t) {
        return true;
    }
    let literal = PLACEHOLDERS
        .split(template)
        .next()
        .map(norm)
        .unwrap_or_default();
    literal.chars().count() >= 18 && actual.contains(&literal)
}

fn find_messages<'a>(data: &'a Catalogue, args: &LookupArgs) -> Vec<&'a Message> {
    if let Some(id) = &args.id {
        return data.messages.iter().filter(|m| &m.id == id).collect();
    }
    if let Some(group) = &args.group {
        return data.messages.iter().filter(|m| &m.group == group).collect();
    }
    if let Some(family) = &args.family {
        return data
            .messages
            .iter()
            .filter(|m| &m.family == family)
            .collect();
    }
    if let Some(needle) = &args.message {
        let words: Vec<String> = norm(needle)
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let mut hits: Vec<(u8, &Message)> = Vec::new();
        for message in &data.messages {
            let mut texts = vec![message.en.as_str()];
            texts.extend(message.localizations.values().map(String::as_str));
            if texts.iter().any(|text| matches_actual(needle, text)) {
                hits.push((0, message));
                continue;
            }
            let hay = norm(&texts.join(" "));
            let score = words
                .iter()
                .filter(|word| hay.contains(word.as_str()))
                .count();
            if !words.is_empty() && score == words.len() {
                hits.push((1, message));
            }
        }
        hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
        return hits.into_iter().map(|(_, message)| message).collect();
    }
    Vec::new()
}

fn print_entry(data: &Catalogue, message: &Message, lang: Option<&str>) {
    let family = data
        .family_definitions
        .get(&message.family)
        .cloned()
        .unwrap_or(Family {
            label: message.family_label.clone(),
            symptoms: Vec::new(),
            steps: Vec::new(),
            guard: None,
            example_bad: None,
            example_good: None,
            example_alt: None,
        });
    println!("[{}] {}", message.id, message.family_label);
    println!("  group:  {} — {}", message.group, message.group_label);
    println!("  family: {}", message.family);
    println!("  EN: {}", message.en);
    let mut locales: Vec<&String> = message.localizations.keys().collect();
    locales.sort();
    for locale in locales {
        if locale == "en" {
            continue;
        }
        if let Some(wanted) = lang {
            if locale != wanted {
                continue;
            }
        }
        if let Some(text) = message.localizations.get(locale) {
            if !text.is_empty() {
                println!("  {}: {}", locale.to_uppercase(), text);
            }
        }
    }
    println!("\n  Repair procedure:");
    for (i, step) in family.steps.iter().enumerate() {
        println!("    {}. {}", i + 1, step);
    }
    if let Some(guard) = &family.guard {
        println!("\n  Precision guard: {}", guard);
    }
    if let Some(example) = &family.example_bad {
        println!("\n  Bad:  {}", example);
    }
    if let Some(example) = &family.example_good {
        println!("  Good: {}", example);
    }
    if let Some(example) = &family.example_alt {
        println!("  Alt:  {}", example);
    }
}

fn run_lookup(args: LookupArgs) -> ExitCode {
    let data = catalogue::load();
    if args.list_families {
        for (key, family) in &data.family_definitions {
            println!("{key}\t{}", family.label);
        }
        return ExitCode::SUCCESS;
    }
    let found = find_messages(&data, &args);
    if found.is_empty() {
        eprintln!("no matching message; use --message with an exact fragment or --id");
        return ExitCode::FAILURE;
    }
    if args.json {
        let entries: Vec<serde_json::Value> = found
            .iter()
            .map(|message| {
                let mut value = serde_json::to_value(message).unwrap_or(serde_json::Value::Null);
                if let Some(object) = value.as_object_mut() {
                    let repair = data
                        .family_definitions
                        .get(&message.family)
                        .cloned()
                        .unwrap_or(Family {
                            label: message.family_label.clone(),
                            symptoms: Vec::new(),
                            steps: Vec::new(),
                            guard: None,
                            example_bad: None,
                            example_good: None,
                            example_alt: None,
                        });
                    object.insert("repair".into(), serde_json::to_value(repair).unwrap());
                }
                value
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&entries).unwrap());
        return ExitCode::SUCCESS;
    }
    if args.list || found.len() > 1 {
        for message in found {
            println!("{}\t{}", message.id, message.en);
        }
        return ExitCode::SUCCESS;
    }
    print_entry(&data, found[0], args.lang.as_deref());
    ExitCode::SUCCESS
}

fn run_context(args: ContextArgs) -> ExitCode {
    match context::inspect(&args.file, args.line, args.radius) {
        Ok(result) => {
            if args.json {
                println!("{}", serde_json::to_string_pretty(&result).unwrap());
            } else {
                print!("{}", context::render(&result));
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Lookup(args) => run_lookup(args),
        Command::Context(args) => run_context(args),
        Command::BuildCatalogue(args) => {
            let mut paths = args.xlf;
            if let Some(resources) = &args.resources {
                match build::discover_xlf(resources) {
                    Ok(found) => paths.extend(found),
                    Err(message) => {
                        eprintln!("{message}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            if paths.is_empty() {
                eprintln!("provide --resources or at least one --xlf");
                return ExitCode::FAILURE;
            }
            let mut seen = std::collections::HashSet::new();
            paths.retain(|path| seen.insert(path.clone()));
            match build::run(paths, &args.families, &args.out, args.index_dir.as_deref()) {
                Ok((count, locales)) => {
                    println!(
                        "wrote {count} messages ({}) to {}",
                        locales.join(", "),
                        args.out.display()
                    );
                    ExitCode::SUCCESS
                }
                Err(message) => {
                    eprintln!("{message}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args_for_message(text: &str) -> LookupArgs {
        LookupArgs {
            id: None,
            message: Some(text.to_string()),
            group: None,
            family: None,
            list: false,
            list_families: false,
            lang: None,
            json: false,
        }
    }

    #[test]
    fn known_id_exists() {
        let data = catalogue::load();
        let args = LookupArgs {
            id: Some("527.5".into()),
            message: None,
            group: None,
            family: None,
            list: false,
            list_families: false,
            lang: None,
            json: false,
        };
        let found = find_messages(&data, &args);
        assert_eq!(found.len(), 1);
        assert!(found[0].localizations.contains_key("ja"));
        assert!(found[0].localizations.contains_key("de"));
        assert!(found[0].localizations.contains_key("fr"));
    }

    #[test]
    fn localized_text_matches() {
        let data = catalogue::load();
        for text in [
            "Der Typ ist des Parameters",
            "Le type du paramètre",
            "El tipo del parámetro",
            "O tipo de parâmetro",
            "Typ parametru",
        ] {
            let found = find_messages(&data, &args_for_message(text));
            assert!(
                found.iter().any(|message| message.id == "527.5"),
                "no match for {text}"
            );
        }
    }

    #[test]
    fn wraps_placeholders() {
        let actual =
            "The type of the parameter $name is different in the calling and in the called method.";
        let template =
            "The type of the parameter ^0 is different in the calling and in the called method.";
        assert!(matches_actual(actual, template));
    }
}
