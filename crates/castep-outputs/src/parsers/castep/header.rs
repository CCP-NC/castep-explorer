//! Header sections of a `.castep` run: build info, run timings, parallel efficiency,
//! continuation, warnings, memory estimates, title and the `... Parameters` options.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::block::Block;
use super::util::{
    banner_content, is_blank, is_border, normalise_key, normalise_string, numbers_in,
};
use super::{CastepFilters, Ctx};
use crate::error::ParseError;
use crate::num::parse_f64;
use crate::reader::LineReader;

/// Does `line` begin a new run (the build-info banner)?
pub fn starts_run(line: &str) -> bool {
    line.trim_start().starts_with("Compiled for")
}

/// Build information from the `Compiled for` banner.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct BuildInfo {
    /// The first two banner lines joined into one string.
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compiler: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comms: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mathlibs: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fft_lib: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fundamental_constants_values: Option<String>,
    /// Any other `key: value` line of the banner, keyed by its snake_case name.
    #[serde(flatten)]
    pub other: BTreeMap<String, String>,
}

/// One row of a memory/scratch estimate table (memory and disk in MB).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MemoryEst {
    pub memory: f64,
    pub disk: f64,
}

/// A value in the `... Parameters` options. Numbers followed by a unit become
/// `List([number, unit, ...])`, as upstream tuples did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(untagged)]
pub enum OptionValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<OptionValue>),
    Map(BTreeMap<String, OptionValue>),
}

/// One options group, e.g. `general` or `basis set`.
pub type ParamGroup = BTreeMap<String, OptionValue>;

/// All options groups of a run, keyed by normalised group name.
pub type ParamOptions = BTreeMap<String, ParamGroup>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct HeaderSections {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_info: Option<BuildInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_started: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initialisation_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculation_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finalisation_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_time: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_memory_use: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parallel_efficiency: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warning: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_estimate: Vec<BTreeMap<String, MemoryEst>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<ParamOptions>,
}

impl HeaderSections {
    /// Try to recognise a section starting at `line`; if so consume it (reading
    /// further lines from `r` as needed) and return `Ok(true)`.
    pub(super) fn handle<R: BufRead>(
        &mut self,
        line: &str,
        r: &mut LineReader<R>,
        ctx: &Ctx,
    ) -> Result<bool, ParseError> {
        let sys = ctx.wants(CastepFilters::SYS_INFO);
        let params = ctx.wants(CastepFilters::PARAMETERS);

        if starts_run(line) {
            let Some(block) = Block::read_until(r, line, is_blank, 1, false)? else {
                return Ok(true);
            };
            if sys {
                self.build_info = Some(process_buildinfo(&block));
            }
            return Ok(true);
        }

        if line.contains("Run started") {
            if sys {
                match line.split_once(':') {
                    Some((_, value)) => self.time_started = Some(normalise_string(value)),
                    None => r.warn("'Run started' line has no value"),
                }
            }
            return Ok(true);
        }

        if line.contains("Initialisation time") {
            let end = |l: &str| is_blank(l) || l.contains('<');
            let Some(mut block) = Block::read_until(r, line, end, 1, true)? else {
                return Ok(true);
            };
            // A '<' line marks the start of external files: hand it back to the main loop.
            if block.len() > 1 && block.lines.last().is_some_and(|l| l.contains('<')) {
                block.remove_bounds(0, 1);
                r.unread();
            }
            if sys {
                self.apply_finalisation(&block, r);
            }
            return Ok(true);
        }

        if line.starts_with("Overall parallel efficiency rating") {
            if sys {
                match numbers_in(line).first().and_then(|t| parse_f64(t)) {
                    Some(v) => self.parallel_efficiency = Some(v),
                    None => r.warn("could not read parallel efficiency"),
                }
            }
            return Ok(true);
        }

        if line.starts_with("Reading continuation data") {
            if sys {
                if let Some(tok) = line.split_whitespace().last() {
                    self.continuation = Some(tok.to_owned());
                }
            }
            return Ok(true);
        }

        if is_border(line, '?') {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, '?'), 1, false)? else {
                return Ok(true);
            };
            if sys {
                let inner: Vec<&str> = block
                    .iter()
                    .skip(1)
                    .take(block.len().saturating_sub(2))
                    .map(str::trim)
                    .collect();
                self.warning.push(inner.join(" "));
            }
            return Ok(true);
        }

        if let Some(lead) = warning_lead(line) {
            if sys {
                let mut warn = line.trim().to_owned();
                while let Some(next) = r.next_line()? {
                    if is_continuation(next, lead) {
                        warn.push(' ');
                        warn.push_str(next.trim());
                    } else {
                        r.unread();
                        break;
                    }
                }
                self.warning.push(warn);
            }
            return Ok(true);
        }

        if is_memory_start(line) {
            let Some(block) = Block::read_until(r, line, is_dash_border, 1, false)? else {
                return Ok(true);
            };
            if sys {
                self.memory_estimate.push(process_memory_est(&block));
            }
            return Ok(true);
        }

        if banner_content(line, '*') == Some("Title") {
            if params {
                let next = r.next_line()?.map(|s| s.trim().to_owned());
                match next {
                    Some(title) => self.title = Some(title),
                    None => r.warn("end of file before the title line"),
                }
            }
            return Ok(true);
        }

        if params_header(line) {
            let Some(block) = Block::read_until(r, line, |l| is_border(l, '*'), 1, false)? else {
                return Ok(true);
            };
            if params {
                self.options = Some(process_params(&block, r));
            }
            return Ok(true);
        }

        Ok(false)
    }

    /// `_process_finalisation`: `key = value` timing lines of the final printout.
    fn apply_finalisation<R: BufRead>(&mut self, block: &Block, r: &mut LineReader<R>) {
        for (i, line) in block.lines.iter().enumerate() {
            if is_blank(line) {
                continue;
            }
            let line_no = block.line_no(i);
            let Some((key, val)) = line.split_once('=') else {
                r.warn_at(line_no, format!("unparsed final printout line: {line}"));
                continue;
            };
            let Some(v) = numbers_in(val).first().and_then(|t| parse_f64(t)) else {
                r.warn_at(line_no, format!("no number in final printout line: {line}"));
                continue;
            };
            match normalise_key(key).as_str() {
                "initialisation_time" => self.initialisation_time = Some(v),
                "calculation_time" => self.calculation_time = Some(v),
                "finalisation_time" => self.finalisation_time = Some(v),
                "total_time" => self.total_time = Some(v),
                "peak_memory_use" => self.peak_memory_use = Some(v),
                _ => {}
            }
        }
    }
}

/// Is `lead` (the whitespace captured by a warning line) followed by more whitespace?
fn is_continuation(line: &str, lead: &str) -> bool {
    !is_blank(line)
        && line
            .strip_prefix(lead)
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
}

/// Port of `(?:\s*[^:]+:)?(\s*)warning` (case-insensitive, anchored at the start).
/// Returns the whitespace captured as group 1.
fn warning_lead(line: &str) -> Option<&str> {
    if let Some((head, tail)) = line.split_once(':') {
        if !head.trim().is_empty() {
            let rest = tail.trim_start();
            let ws = tail.get(..tail.len() - rest.len())?;
            if starts_with_ci(rest, "warning") {
                return Some(ws);
            }
        }
    }
    let rest = line.trim_start();
    let ws = line.get(..line.len() - rest.len())?;
    starts_with_ci(rest, "warning").then_some(ws)
}

fn is_dash_border(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && t.chars().all(|c| c == '+' || c == '-')
}

/// `^\s*[+-]+\s*MEMORY AND SCRATCH[\w\s]+\s*[+-]+\s*$`
fn is_memory_start(line: &str) -> bool {
    let t0 = line.trim_start();
    let t = t0.trim_start_matches(['+', '-']);
    if t.len() == t0.len() {
        return false;
    }
    let Some(rest) = t.trim_start().strip_prefix("MEMORY AND SCRATCH") else {
        return false;
    };
    let tail = rest.trim_end();
    let content = tail.trim_end_matches(['+', '-']);
    content.len() < tail.len()
        && !content.is_empty()
        && content
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c.is_whitespace())
}

/// `^\s*\*+\s*[^*]+ Parameters\s*\*+\s*$`
fn params_header(line: &str) -> bool {
    let Some(inner) = banner_content(line, '*') else {
        return false;
    };
    !inner.contains('*')
        && inner
            .strip_suffix(" Parameters")
            .is_some_and(|x| !x.trim().is_empty())
}

/// `_process_buildinfo`.
fn process_buildinfo(block: &Block) -> BuildInfo {
    let summary = block
        .iter()
        .take(2)
        .map(normalise_string)
        .collect::<Vec<_>>()
        .join(" ");
    let mut info = BuildInfo {
        summary,
        ..Default::default()
    };
    for line in block.iter().skip(2) {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let key = normalise_key(&normalise_string(key));
        let val = normalise_string(val);
        match key.as_str() {
            "compiler" => info.compiler = Some(val),
            "comms" => info.comms = Some(val),
            "mathlibs" => info.mathlibs = Some(val),
            "fft_lib" => info.fft_lib = Some(val),
            "fundamental_constants_values" => info.fundamental_constants_values = Some(val),
            _ => {
                info.other.insert(key, val);
            }
        }
    }
    info
}

/// A number at the start of `s`, which must be preceded by whitespace and followed by
/// ` MB`. Returns the value and the text after the unit.
fn mem_value(s: &str) -> Option<(f64, &str)> {
    let t = s.trim_start();
    if t.len() == s.len() {
        return None;
    }
    let run = t
        .bytes()
        .take_while(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
        .count();
    (1..=run).rev().find_map(|n| {
        let v = parse_f64(t.get(..n)?)?;
        let rest = t.get(n..)?.strip_prefix(" MB")?;
        Some((v, rest))
    })
}

/// `\s*\|([A-Za-z ]+)\s+?NUM MB\s+?NUM MB` as one table row.
fn memory_row(line: &str) -> Option<(String, MemoryEst)> {
    let t = line.trim_start().strip_prefix('|')?;
    let run = t
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic() || *b == b' ')
        .count();
    let key = t.get(..run)?.trim_end();
    if key.is_empty() {
        return None;
    }
    let (memory, rest) = mem_value(t.get(key.len()..)?)?;
    let (disk, _) = mem_value(rest)?;
    Some((normalise_key(key), MemoryEst { memory, disk }))
}

/// `_process_memory_est`.
fn process_memory_est(block: &Block) -> BTreeMap<String, MemoryEst> {
    block.iter().filter_map(memory_row).collect()
}

/// `_process_finalisation`-adjacent helper: a `* ... *` header line whose text is the
/// options group name. Port of `\s*\*+ ([A-Za-z -]+) \*+` (group 1 returned).
fn group_header(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let rest = t.trim_start_matches('*');
    if rest.len() == t.len() {
        return None;
    }
    let body = rest.strip_prefix(' ')?;
    let end = body
        .find(|c: char| !(c.is_ascii_alphabetic() || c == ' ' || c == '-'))
        .unwrap_or(body.len());
    (1..=end)
        .rev()
        .find(|&k| body.get(k..).is_some_and(|s| s.starts_with(" *")))
        .and_then(|k| body.get(..k))
}

/// `\s*output (?P<key>.*) unit\s*:\s*(?P<val>.*)`: the greedy key ends at the last
/// ` unit` that is followed by a colon.
fn output_unit(line: &str) -> Option<(String, String)> {
    let rest = line.trim_start().strip_prefix("output ")?;
    let mut found = None;
    for (k, _) in rest.match_indices(" unit") {
        let Some(after) = rest.get(k + 5..) else {
            continue;
        };
        if let Some(tail) = after.trim_start().strip_prefix(':') {
            found = Some((k, tail.trim_start()));
        }
    }
    let (k, val) = found?;
    Some((normalise_string(rest.get(..k)?), normalise_string(val)))
}

/// `key : value` split on every colon; the last part is the value.
fn colon_entry(line: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = line.split(':').collect();
    let (val, keys) = parts.split_last()?;
    if keys.is_empty() {
        return None;
    }
    let key = keys
        .iter()
        .map(|k| normalise_string(k))
        .collect::<Vec<_>>()
        .join(" ");
    Some((key.trim().to_owned(), normalise_string(val)))
}

/// Does the token start with something `NUMBER_RE` would match?
fn starts_with_number(tok: &str) -> bool {
    numbers_in(tok).first().is_some_and(|n| tok.starts_with(n))
}

/// Type a numeric token: int, rational (as float) or float. `None` if not a number.
fn scalar_number(tok: &str) -> Option<OptionValue> {
    let unsigned = tok.strip_prefix(['+', '-']).unwrap_or(tok);
    if !unsigned.is_empty() && unsigned.bytes().all(|b| b.is_ascii_digit()) {
        return tok.parse::<i64>().ok().map(OptionValue::Int);
    }
    if let Some((n, d)) = tok.split_once('/') {
        let (n, d) = (n.parse::<i64>().ok()?, d.parse::<i64>().ok()?);
        if d != 0 {
            return Some(OptionValue::Float(n as f64 / d as f64));
        }
        return None;
    }
    let floaty = tok
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'));
    if floaty && tok.bytes().any(|b| b.is_ascii_digit()) {
        return tok
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(OptionValue::Float);
    }
    None
}

/// Value of a `key : value` options line.
fn option_value(val: &str) -> OptionValue {
    let mut toks = val.split_whitespace();
    let Some(first) = toks.next() else {
        return OptionValue::Str(val.to_owned());
    };
    if !starts_with_number(first) {
        return OptionValue::Str(val.to_owned());
    }
    let Some(typed) = scalar_number(first) else {
        return OptionValue::Str(val.to_owned());
    };
    let units: Vec<OptionValue> = toks.map(|t| OptionValue::Str(t.to_owned())).collect();
    if units.is_empty() {
        typed
    } else {
        let mut out = vec![typed];
        out.extend(units);
        OptionValue::List(out)
    }
}

/// `determine_type` + conversion for the developer-code tokens (bools allowed).
fn devel_scalar(v: &str) -> OptionValue {
    match v.to_ascii_lowercase().as_str() {
        "t" | "true" => OptionValue::Bool(true),
        "f" | "false" => OptionValue::Bool(false),
        _ => scalar_number(v).unwrap_or_else(|| OptionValue::Str(v.to_owned())),
    }
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn word_at(b: &[u8], i: usize) -> bool {
    b.get(i).is_some_and(|&c| is_word(c))
}

/// `\b` at byte index `i`.
fn boundary(b: &[u8], i: usize) -> bool {
    let before = i > 0 && word_at(b, i - 1);
    before != word_at(b, i)
}

/// End of the maximal run of bytes from `from` satisfying `pred`.
fn run_end(b: &[u8], from: usize, pred: impl Fn(u8) -> bool) -> usize {
    let mut q = from;
    while b.get(q).is_some_and(|&c| pred(c)) {
        q += 1;
    }
    q
}

/// Spans of `[A-Za-z0-9_]+[:=][^ \t\n;]+` in `s`.
fn devel_value_spans(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut p = 0;
    while p < b.len() {
        let q = run_end(b, p, is_word);
        if q > p && matches!(b.get(q), Some(b':' | b'=')) {
            let e = run_end(b, q + 1, |c| !matches!(c, b' ' | b'\t' | b'\n' | b';'));
            if e > q + 1 {
                out.push((p, e));
                p = e;
                continue;
            }
        }
        p += 1;
    }
    out
}

/// Spans of `([A-Za-z0-9_]+):(?:.*):end\1` (case-insensitive, greedy `.*`) in `s`.
fn devel_block_spans(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let lower = s.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut p = 0;
    while p < b.len() {
        let q = run_end(b, p, is_word);
        if q > p && b.get(q) == Some(&b':') {
            let pat = format!(":end{}", lower.get(p..q).unwrap_or_default());
            if let Some(pos) = lower.get(q + 1..).and_then(|t| t.rfind(&pat)) {
                let end = q + 1 + pos + pat.len();
                out.push((p, end));
                p = end;
                continue;
            }
        }
        p += 1;
    }
    out
}

/// Spans of `(?<![:=])\b[A-Za-z_-]+\b(?![:=])` in `s`.
fn devel_present_spans(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let cls = |c: u8| c.is_ascii_alphabetic() || c == b'_' || c == b'-';
    let mut out = Vec::new();
    let mut p = 0;
    while p < b.len() {
        let start_ok = b.get(p).is_some_and(|&c| cls(c))
            && !(p > 0 && matches!(b.get(p - 1), Some(b':' | b'=')))
            && boundary(b, p);
        if start_ok {
            let run = run_end(b, p, cls);
            let found = (p + 1..=run)
                .rev()
                .find(|&k| boundary(b, k) && !matches!(b.get(k), Some(b':' | b'=')));
            if let Some(k) = found {
                out.push((p, k));
                p = k;
                continue;
            }
        }
        p += 1;
    }
    out
}

fn split_kv(m: &str) -> (&str, &str) {
    m.split_once([':', '=']).unwrap_or((m, ""))
}

/// `_parse_devel_code_block`: developer-code lines joined into one string and
/// picked apart with the upstream regular expressions.
fn devel_code(lines: &[String]) -> ParamGroup {
    let mut main = lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
    main = strip_endblock(&main);

    let mut out: ParamGroup = BTreeMap::new();
    let groups: Vec<String> = devel_block_spans(&main)
        .into_iter()
        .filter_map(|(s, e)| main.get(s..e).map(str::to_owned))
        .collect();
    for group in groups {
        let mut parts = group.split(':');
        let title = normalise_key(parts.next().unwrap_or_default());
        let body = parts.next().unwrap_or_default();
        let mut block: ParamGroup = BTreeMap::new();
        let mut rest = body.to_owned();
        for (s, e) in devel_value_spans(body) {
            let Some(m) = body.get(s..e) else {
                continue;
            };
            let (key, val) = split_kv(m);
            block.insert(normalise_key(key), devel_scalar(val));
            rest = rest.replace(m, "");
        }
        if !rest.trim().is_empty() {
            let data = rest.split_whitespace().map(devel_scalar).collect();
            block.insert("data".to_owned(), OptionValue::List(data));
        }
        match out.get_mut(&title) {
            Some(OptionValue::Map(existing)) => existing.extend(block),
            _ => {
                out.insert(title, OptionValue::Map(block));
            }
        }
        main = main.replace(group.as_str(), "");
    }

    for (s, e) in devel_value_spans(&main) {
        let Some(m) = main.get(s..e) else {
            continue;
        };
        let (key, val) = split_kv(m);
        let mut key = normalise_key(key);
        if out.contains_key(&key) {
            key = format!("_{key}");
        }
        out.insert(key, devel_scalar(val));
    }

    for (s, e) in devel_present_spans(&main) {
        let Some(word) = main.get(s..e) else {
            continue;
        };
        let mut key = normalise_key(word);
        if out.contains_key(&key) {
            key = format!("_{key}");
        }
        out.insert(key, OptionValue::Null);
    }
    out
}

/// `re.sub(r"%endblock\s+devel_code", "", s, flags=re.IGNORECASE)`.
fn strip_endblock(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    let mut from = 0;
    while let Some(pos) = lower
        .get(from..)
        .and_then(|t| t.find("%endblock"))
        .map(|p| p + from)
    {
        let after = pos + "%endblock".len();
        let tail = lower.get(after..).unwrap_or_default();
        let rest = tail.trim_start();
        let ws = tail.len() - rest.len();
        if ws > 0 && rest.starts_with("devel_code") {
            out.push_str(s.get(last..pos).unwrap_or_default());
            last = after + ws + "devel_code".len();
            from = last;
        } else {
            from = after;
        }
    }
    out.push_str(s.get(last..).unwrap_or_default());
    out
}

/// `_process_params`: a free-form two-level key/value structure.
fn process_params<R: BufRead>(block: &Block, r: &mut LineReader<R>) -> ParamOptions {
    let mut opt: ParamOptions = BTreeMap::new();
    let mut curr: ParamGroup = BTreeMap::new();
    let mut group = String::new();
    let mut cur = block.cursor();

    while let Some(line) = cur.next() {
        if line.contains("Developer Code") {
            let header_line = cur.line_no();
            let mut content = Vec::new();
            let mut closed = false;
            for l in cur.by_ref() {
                if is_border(l, '*') {
                    closed = true;
                    break;
                }
                content.push(l.to_owned());
            }
            if closed {
                opt.insert("devel_code".to_owned(), devel_code(&content));
            } else {
                r.warn_at(
                    header_line,
                    "truncated Developer Code block; section skipped",
                );
            }
            continue;
        }
        if let Some(name) = group_header(line) {
            if !curr.is_empty() {
                opt.insert(group.clone(), std::mem::take(&mut curr));
            }
            group = normalise_string(&name.replace("Parameters", "")).to_lowercase();
            continue;
        }
        if let Some((key, val)) = output_unit(line) {
            opt.entry("output_units".to_owned())
                .or_default()
                .insert(key, OptionValue::Str(val));
            continue;
        }
        if let Some((key, val)) = colon_entry(line) {
            curr.insert(key, option_value(&val));
        }
    }
    if !curr.is_empty() {
        opt.insert(group, curr);
    }
    opt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_leads() {
        assert_eq!(warning_lead(" WARNING - x"), Some(" "));
        assert_eq!(warning_lead(" Warning in foo: bar"), Some(" "));
        assert_eq!(warning_lead("TS: Warning - x"), Some(" "));
        assert_eq!(warning_lead("  foo: nothing"), None);
        assert_eq!(warning_lead("   warning"), Some("   "));
    }

    #[test]
    fn group_headers() {
        assert_eq!(
            group_header(" ***** General Parameters *****"),
            Some("General Parameters")
        );
        assert_eq!(
            group_header(" *** Constrained DFT - deltaSCF ***"),
            Some("Constrained DFT - deltaSCF")
        );
        assert_eq!(group_header(" *** Developer 2 ***"), None);
        assert_eq!(group_header("****"), None);
    }

    #[test]
    fn numbers_and_units() {
        assert_eq!(option_value("20"), OptionValue::Int(20));
        assert_eq!(
            option_value("0.0100 eV"),
            OptionValue::List(vec![
                OptionValue::Float(0.01),
                OptionValue::Str("eV".into())
            ])
        );
        assert_eq!(option_value("1/A"), OptionValue::Str("1/A".into()));
        assert_eq!(option_value("1/2"), OptionValue::Float(0.5));
        assert_eq!(
            option_value("normal (1)"),
            OptionValue::Str("normal (1)".into())
        );
    }

    #[test]
    fn devel_block_splitting() {
        let lines: Vec<String> = [" PP=T", " PP:", " LJ=T", " LJ_EPS_Ar=120.", " :ENDPP"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let got = devel_code(&lines);
        let mut pp = BTreeMap::new();
        pp.insert("lj".to_owned(), OptionValue::Bool(true));
        pp.insert("lj_eps_ar".to_owned(), OptionValue::Float(120.0));
        assert_eq!(got.get("pp"), Some(&OptionValue::Map(pp)));
        assert_eq!(got.get("_pp"), Some(&OptionValue::Bool(true)));
    }

    #[test]
    fn present_words() {
        let spans = devel_present_spans("PP=T FLAG OTHER=1");
        let words: Vec<&str> = spans
            .iter()
            .map(|&(s, e)| &"PP=T FLAG OTHER=1"[s..e])
            .collect();
        assert_eq!(words, ["FLAG"]);
    }

    #[test]
    fn memory_rows() {
        assert_eq!(
            memory_row("        | BLAS internal memory storage                          0.0 MB         0.0 MB |"),
            Some(("blas_internal_memory_storage".to_owned(), MemoryEst { memory: 0.0, disk: 0.0 }))
        );
        assert_eq!(
            memory_row(
                "| Baseline code, static data and system overhead      239.0 MB         0.0 MB |"
            ),
            None
        );
    }
}
