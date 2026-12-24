//! Read-only lexical context for the statement around a reported line.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

const MULTI_OPS: &[&str] = &[
    ":=", "->", "<=", ">=", "<>", "==", "!=", "&&", "||", "**", "??",
];
const CONTINUE_PREV: &[&str] = &[
    "\\", ",", "+", "-", "*", "/", "^", "&", "|", "=", "(", "[", "{", "&&", "||", "??",
];
const CONTINUE_NEXT: &[&str] = &[
    ")", "]", "}", "+", "-", "*", "/", "^", "&", "|", "&&", "||", "??",
];
const IDENT_CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_$#@";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Word,
    Number,
    String,
    Op,
    Punct,
    Comment,
    Newline,
}

#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    text: String,
    line: usize,
    #[allow(dead_code)]
    col: usize,
    depth: usize,
    separator: bool,
}

#[derive(Debug, Serialize)]
pub struct Arg {
    pub text: String,
    pub line: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct Call {
    pub callee: String,
    pub callee_full: String,
    pub closed: bool,
    pub args: Vec<Arg>,
}

#[derive(Debug, Serialize)]
pub struct ContextResult {
    pub file: String,
    pub reported_line: usize,
    pub statement_lines: [usize; 2],
    pub statement: String,
    pub call: Option<Call>,
    pub delimiters: BTreeMap<String, i64>,
    pub unbalanced: bool,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_with_radius: Option<Vec<String>>,
}

fn is_ident(ch: char) -> bool {
    IDENT_CHARS.contains(ch)
}

fn tokenize(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let n = chars.len();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut col = 1usize;

    while i < n {
        let ch = chars[i];
        if ch == '\r' {
            i += 1;
            continue;
        }
        if ch == '\n' {
            tokens.push(Token {
                kind: Kind::Newline,
                text: "\n".into(),
                line,
                col,
                depth: 0,
                separator: false,
            });
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if ch == ' ' || ch == '\t' || ch == '\u{000c}' || ch == '\u{000b}' {
            i += 1;
            col += 1;
            continue;
        }
        if ch == '/' && i + 1 < n && chars[i + 1] == '/' {
            let start_line = line;
            let start_col = col;
            let mut j = i;
            while j < n && chars[j] != '\r' && chars[j] != '\n' {
                j += 1;
            }
            tokens.push(Token {
                kind: Kind::Comment,
                text: chars[i..j].iter().collect(),
                line: start_line,
                col: start_col,
                depth: 0,
                separator: false,
            });
            col += j - i;
            i = j;
            continue;
        }
        if ch == '/' && i + 1 < n && chars[i + 1] == '*' {
            let start_line = line;
            let start_col = col;
            let mut j = i + 2;
            while j + 1 < n && !(chars[j] == '*' && chars[j + 1] == '/') {
                if chars[j] == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                j += 1;
            }
            j = (j + 2).min(n);
            tokens.push(Token {
                kind: Kind::Comment,
                text: chars[i..j].iter().collect(),
                line: start_line,
                col: start_col,
                depth: 0,
                separator: false,
            });
            i = j;
            continue;
        }
        if ch == '"' || ch == '`' {
            let quote = ch;
            let start_line = line;
            let start_col = col;
            let mut j = i + 1;
            while j < n {
                let c = chars[j];
                if c == '\\' && j + 1 < n {
                    j += 2;
                    col += 2;
                    continue;
                }
                if c == quote {
                    if quote == '"' && j + 1 < n && chars[j + 1] == '"' {
                        j += 2;
                        col += 2;
                        continue;
                    }
                    j += 1;
                    col += 1;
                    break;
                }
                if c == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                j += 1;
            }
            tokens.push(Token {
                kind: Kind::String,
                text: chars[i..j].iter().collect(),
                line: start_line,
                col: start_col,
                depth: 0,
                separator: false,
            });
            i = j;
            continue;
        }
        if ch.is_ascii_digit() {
            let start_line = line;
            let start_col = col;
            let mut j = i;
            while j < n && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }
            tokens.push(Token {
                kind: Kind::Number,
                text: chars[i..j].iter().collect(),
                line: start_line,
                col: start_col,
                depth: 0,
                separator: false,
            });
            col += j - i;
            i = j;
            continue;
        }
        if is_ident(ch) || (ch == '<' && i + 1 < n && chars[i + 1] == '>') {
            let start_line = line;
            let start_col = col;
            let mut j = if ch == '<' { i + 2 } else { i };
            while j < n {
                if is_ident(chars[j]) {
                    j += 1;
                    continue;
                }
                // ${...} interpolation inside a variable name
                if chars[j] == '$' && j + 1 < n && chars[j + 1] == '{' {
                    let mut k = j + 2;
                    while k < n && chars[k] != '}' {
                        k += 1;
                    }
                    j = (k + 1).min(n);
                    continue;
                }
                // token suffix: :C10 or :K12:34
                if chars[j] == ':' && j + 1 < n && (chars[j + 1] == 'C' || chars[j + 1] == 'K') {
                    let mut k = j + 2;
                    let digits_start = k;
                    while k < n && chars[k].is_ascii_digit() {
                        k += 1;
                    }
                    if k > digits_start {
                        if k < n && chars[k] == ':' {
                            let mut m = k + 1;
                            let second = m;
                            while m < n && chars[m].is_ascii_digit() {
                                m += 1;
                            }
                            if m > second {
                                k = m;
                            }
                        }
                        j = k;
                        continue;
                    }
                }
                break;
            }
            tokens.push(Token {
                kind: Kind::Word,
                text: chars[i..j].iter().collect(),
                line: start_line,
                col: start_col,
                depth: 0,
                separator: false,
            });
            col += j - i;
            i = j;
            continue;
        }
        let mut op: Option<&str> = None;
        for candidate in MULTI_OPS {
            let candidate_chars: Vec<char> = candidate.chars().collect();
            if i + candidate_chars.len() <= n
                && chars[i..i + candidate_chars.len()] == candidate_chars[..]
            {
                op = Some(candidate);
                break;
            }
        }
        if let Some(op) = op {
            tokens.push(Token {
                kind: Kind::Op,
                text: op.into(),
                line,
                col,
                depth: 0,
                separator: false,
            });
            i += op.chars().count();
            col += op.chars().count();
            continue;
        }
        tokens.push(Token {
            kind: Kind::Punct,
            text: ch.to_string(),
            line,
            col,
            depth: 0,
            separator: false,
        });
        i += 1;
        col += 1;
    }

    // Assign nesting depth.
    let mut depth = 0usize;
    for token in &mut tokens {
        token.depth = depth;
        if token.kind == Kind::Punct && matches!(token.text.as_str(), "(" | "[" | "{") {
            depth += 1;
        } else if token.kind == Kind::Punct && matches!(token.text.as_str(), ")" | "]" | "}") {
            depth = depth.saturating_sub(1);
        }
    }

    // Mark newlines that separate statements.
    let mut separators = Vec::new();
    for idx in 0..tokens.len() {
        if tokens[idx].kind != Kind::Newline {
            continue;
        }
        let prev = tokens[..idx]
            .iter()
            .rev()
            .find(|t| t.kind != Kind::Comment && t.kind != Kind::Newline);
        let next = tokens[idx + 1..]
            .iter()
            .find(|t| t.kind != Kind::Comment && t.kind != Kind::Newline);
        let mut sep = tokens[idx].depth == 0;
        if let Some(prev) = prev {
            if prev.text == "\\" || CONTINUE_PREV.contains(&prev.text.as_str()) {
                sep = false;
            }
        }
        if let Some(next) = next {
            if CONTINUE_NEXT.contains(&next.text.as_str()) {
                sep = false;
            }
        }
        separators.push((idx, sep));
    }
    for (idx, sep) in separators {
        tokens[idx].separator = sep;
    }
    tokens
}

fn significant(tokens: &[Token]) -> Vec<&Token> {
    tokens
        .iter()
        .filter(|t| t.kind != Kind::Comment && t.kind != Kind::Newline)
        .collect()
}

fn statement_bounds(tokens: &[Token], target_line: usize) -> Option<(usize, usize, usize, usize)> {
    let mut starts = vec![0usize];
    for (idx, token) in tokens.iter().enumerate() {
        if token.kind == Kind::Newline && token.separator {
            starts.push(idx + 1);
        }
    }
    starts.push(tokens.len());

    let mut ranges = Vec::new();
    for pair in starts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let sig = significant(&tokens[a..b]);
        if sig.is_empty() {
            continue;
        }
        let lo = sig.iter().map(|t| t.line).min().unwrap_or(1);
        let hi = sig.iter().map(|t| t.line).max().unwrap_or(1);
        ranges.push((a, b, lo, hi));
    }
    if let Some(range) = ranges
        .iter()
        .find(|(_, _, lo, hi)| *lo <= target_line && target_line <= *hi)
    {
        return Some(*range);
    }
    ranges
        .iter()
        .filter(|(_, _, _, hi)| *hi < target_line)
        .max_by_key(|(_, _, _, hi)| *hi)
        .copied()
        .or_else(|| ranges.first().copied())
}

fn strip_comments(tokens: &[Token]) -> String {
    let mut out = String::new();
    let mut prev: Option<&Token> = None;
    for token in tokens {
        if token.kind == Kind::Comment || token.kind == Kind::Newline || token.text == "\\" {
            continue;
        }
        if let Some(prev) = prev {
            let wordish = matches!(prev.kind, Kind::Word | Kind::Number | Kind::String)
                && matches!(token.kind, Kind::Word | Kind::Number | Kind::String);
            if wordish || prev.text == "," || prev.text == ";" {
                out.push(' ');
            }
        }
        out.push_str(&token.text);
        prev = Some(token);
    }
    out.trim().to_string()
}

fn raw_with_comments_removed(tokens: &[Token]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut buf = String::new();
    for token in tokens {
        if token.kind == Kind::Comment {
            continue;
        }
        if token.kind == Kind::Newline {
            lines.push(std::mem::take(&mut buf));
            continue;
        }
        buf.push_str(&token.text);
        buf.push(' ');
    }
    lines.push(buf);
    lines.join("\n").trim_end().to_string()
}

fn find_call(tokens: &[Token]) -> Option<Call> {
    let sig = significant(tokens);
    for (i, token) in sig.iter().enumerate() {
        if !(token.kind == Kind::Punct && token.text == "(" && i > 0) {
            continue;
        }
        let prev = sig[i - 1];
        if prev.kind != Kind::Word && prev.text != ")" && prev.text != "]" {
            continue;
        }
        let callee_full: String = sig[..i].iter().map(|t| t.text.as_str()).collect();
        let callee = prev.text.clone();
        let mut depth = 0usize;
        let mut close = None;
        for (j, t) in sig.iter().enumerate().skip(i) {
            if t.text == "(" {
                depth += 1;
            } else if t.text == ")" {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
        }
        let Some(close) = close else {
            return Some(Call {
                callee,
                callee_full: callee_full.trim().to_string(),
                closed: false,
                args: Vec::new(),
            });
        };
        let mut args: Vec<Vec<&Token>> = Vec::new();
        let mut cur: Vec<&Token> = Vec::new();
        let mut level: i32 = 0;
        for x in &sig[i + 1..close] {
            if matches!(x.text.as_str(), "(" | "[" | "{") {
                level += 1;
            } else if matches!(x.text.as_str(), ")" | "]" | "}") {
                level -= 1;
            }
            if x.text == ";" && level == 0 {
                args.push(std::mem::take(&mut cur));
            } else {
                cur.push(x);
            }
        }
        if !cur.is_empty() || !args.is_empty() {
            args.push(cur);
        }
        let args = args
            .into_iter()
            .map(|arg| Arg {
                text: arg
                    .iter()
                    .filter(|t| t.text != "\\")
                    .map(|t| t.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                line: arg.first().map(|t| t.line),
            })
            .collect();
        return Some(Call {
            callee,
            callee_full: callee_full.trim().to_string(),
            closed: true,
            args,
        });
    }
    None
}

fn delimiter_state(tokens: &[Token]) -> BTreeMap<String, i64> {
    let mut counts = BTreeMap::new();
    for key in ["(", "[", "{"] {
        counts.insert(key.to_string(), 0i64);
    }
    for token in tokens {
        if token.kind != Kind::Punct {
            continue;
        }
        if let Some(value) = counts.get_mut(&token.text) {
            *value += 1;
            continue;
        }
        let opener = match token.text.as_str() {
            ")" => Some("("),
            "]" => Some("["),
            "}" => Some("{"),
            _ => None,
        };
        if let Some(opener) = opener {
            *counts.entry(opener.to_string()).or_insert(0) -= 1;
        }
    }
    counts
}

pub fn inspect(path: &Path, line: usize, radius: usize) -> Result<ContextResult, String> {
    let source =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let lines: Vec<&str> = source.lines().collect();
    let tokens = tokenize(&source);
    let (a, b, lo, hi) =
        statement_bounds(&tokens, line).ok_or_else(|| "no statement found".to_string())?;
    let toks = &tokens[a..b];
    let call = find_call(toks);
    let delimiters = delimiter_state(toks);
    let unbalanced = delimiters.values().any(|v| *v != 0);
    let mut result = ContextResult {
        file: path.display().to_string(),
        reported_line: line,
        statement_lines: [lo, hi],
        statement: strip_comments(toks),
        call,
        delimiters,
        unbalanced,
        source: raw_with_comments_removed(toks),
        source_with_radius: None,
    };
    if radius > 0 {
        let r0 = lo.saturating_sub(radius).max(1);
        let r1 = (hi + radius).min(lines.len());
        result.source_with_radius = Some(
            (r0..=r1)
                .map(|n| format!("{n:>5}: {}", lines[n - 1]))
                .collect(),
        );
    }
    Ok(result)
}

pub fn render(result: &ContextResult) -> String {
    let mut out = String::new();
    let [lo, hi] = result.statement_lines;
    let _ = writeln!(
        out,
        "{}: reported line {}; statement lines {}-{}",
        result.file, result.reported_line, lo, hi
    );
    let _ = writeln!(out, "--- statement (comments removed) ---");
    let _ = writeln!(out, "{}", result.statement);
    if result.unbalanced {
        let _ = writeln!(out, "--- delimiter balance ---");
        for (key, value) in &result.delimiters {
            if *value != 0 {
                let _ = writeln!(out, "{key}: {value:+}");
            }
        }
    }
    if let Some(call) = &result.call {
        let _ = writeln!(out, "--- top-level call ---");
        let _ = writeln!(out, "callee: {}", call.callee);
        if !call.callee_full.is_empty() && call.callee_full != call.callee {
            let _ = writeln!(out, "statement before call: {}", call.callee_full);
        }
        if !call.closed {
            let _ = writeln!(out, "closing parenthesis: MISSING");
        }
        for (n, arg) in call.args.iter().enumerate() {
            let line = arg
                .line
                .map(|l| l.to_string())
                .unwrap_or_else(|| "?".to_string());
            let _ = writeln!(out, "arg {} (line {}): {}", n + 1, line, arg.text);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "// sample\nvar $r : Text\n$r:=String:C10($n; \\\n  \"fmt\") // trailing comment\n$x:=Callee(\"text\"; /* inline; comment */ $n)\n";

    #[test]
    fn suffix_comments_multiline() {
        let tokens = tokenize(SOURCE);
        let (a, b, lo, hi) = statement_bounds(&tokens, 3).unwrap();
        assert_eq!((lo, hi), (3, 4));
        let call = find_call(&tokens[a..b]).unwrap();
        assert_eq!(call.callee, "String:C10");
        assert_eq!(
            call.args
                .iter()
                .map(|a| a.text.as_str())
                .collect::<Vec<_>>(),
            vec!["$n", "\"fmt\""]
        );
        assert!(!delimiter_state(&tokens[a..b]).values().any(|v| *v != 0));
    }

    #[test]
    fn string_semicolon_is_not_split() {
        let tokens = tokenize(SOURCE);
        let (a, b, _, _) = statement_bounds(&tokens, 5).unwrap();
        let call = find_call(&tokens[a..b]).unwrap();
        assert_eq!(call.callee, "Callee");
        assert_eq!(
            call.args
                .iter()
                .map(|a| a.text.as_str())
                .collect::<Vec<_>>(),
            vec!["\"text\"", "$n"]
        );
    }

    #[test]
    fn detects_unbalanced_delimiters() {
        let tokens = tokenize("$x:=Callee(\"text\"\n");
        let (a, b, _, _) = statement_bounds(&tokens, 1).unwrap();
        let delimiters = delimiter_state(&tokens[a..b]);
        assert_eq!(delimiters["("], 1);
    }
}
