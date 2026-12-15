//! Hand-written replacements for the handful of regular expressions the upstream
//! `.castep` parser leans on (`NUMBER_RE`, `gen_table_re`, atom references...).

use crate::num::parse_f64;

/// Collapse runs of whitespace to single spaces and trim (`normalise_string`).
pub fn normalise_string(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lower-case, replace every run of non-alphanumeric characters (and `_`) by a single `_`,
/// and strip leading/trailing `_` (`normalise_key`).
pub fn normalise_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if pending && !out.is_empty() {
                out.push('_');
            }
            pending = false;
            out.extend(c.to_lowercase());
        } else {
            pending = true;
        }
    }
    out
}

pub fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn digits_end(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    i
}

/// End index of the number starting exactly at `i` following upstream's `NUMBER_RE`
/// (exponent numbers, then floats like `1.`/`.5`/`1.5`, then bare integers).
fn number_end_at(b: &[u8], i: usize) -> Option<usize> {
    let mut p = i;
    if matches!(b.get(p), Some(b'+' | b'-')) {
        p += 1;
    }
    let d1_start = p;
    let d1_end = digits_end(b, p);
    let base_end = if b.get(d1_end) == Some(&b'.') {
        let d2_end = digits_end(b, d1_end + 1);
        if d1_end > d1_start || d2_end > d1_end + 1 {
            d2_end
        } else {
            return None;
        }
    } else if d1_end > d1_start {
        // integer: lookbehind forbids a preceding '.', lookahead forbids a following '.'
        if d1_start > 0 && b.get(d1_start - 1) == Some(&b'.') {
            return None;
        }
        d1_end
    } else {
        return None;
    };
    if matches!(b.get(base_end), Some(b'e' | b'E')) {
        let mut q = base_end + 1;
        if matches!(b.get(q), Some(b'+' | b'-')) {
            q += 1;
        }
        let e_end = digits_end(b, q).min(q + 3);
        if e_end > q {
            return Some(e_end);
        }
    }
    Some(base_end)
}

/// All numeric substrings of `line` (`get_numbers` upstream).
pub fn numbers_in(line: &str) -> Vec<&str> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match number_end_at(b, i) {
            Some(end) if end > i => {
                // Both ends are ASCII so the slice boundaries are valid char boundaries.
                if let Some(s) = line.get(i..end) {
                    out.push(s);
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

/// [`numbers_in`] converted to `f64` (tokens that fail to convert are dropped).
pub fn floats_in(line: &str) -> Vec<f64> {
    numbers_in(line).into_iter().filter_map(parse_f64).collect()
}

/// If `line` is a banner such as `******* Title *******` (border char `fill`),
/// return the trimmed content between the borders. `gen_table_re(content, fill+)`.
pub fn banner_content(line: &str, fill: char) -> Option<&str> {
    let t = line.trim();
    let inner = t.strip_prefix(fill)?.trim_start_matches(fill);
    if inner.is_empty() {
        return (t.chars().count() >= 2).then_some("");
    }
    let inner = inner.strip_suffix(fill)?.trim_end_matches(fill);
    Some(inner.trim())
}

/// A line made only of whitespace and (at least one) `fill` characters.
pub fn is_border(line: &str, fill: char) -> bool {
    let t = line.trim();
    !t.is_empty() && t.chars().all(|c| c == fill)
}

/// Species label with optional `:tag` and `[label]` as printed by CASTEP, e.g. `Si`, `N:Tag`.
pub fn is_species_token(tok: &str) -> bool {
    let mut chars = tok.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_uppercase() {
        return false;
    }
    let head: String = tok
        .chars()
        .skip(1)
        .take_while(|c| c.is_ascii_lowercase())
        .collect();
    if head.len() > 2 {
        return false;
    }
    let rest = &tok[1 + head.len()..];
    rest.is_empty()
        || (rest.starts_with(':')
            && rest.len() > 1
            && rest[1..].chars().all(|c| c.is_alphanumeric() || c == '_'))
}

/// Find `<species> <index> <x> <y> <z>` anywhere in the line's whitespace tokens
/// (upstream `ATOMIC_DATA_3VEC.search`). Returns `(species, index, [x, y, z])`.
pub fn find_atom_vec3(line: &str) -> Option<(&str, usize, [f64; 3])> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    toks.windows(5).find_map(|w| {
        let [sp, idx, x, y, z] = w else { return None };
        if !is_species_token(sp) {
            return None;
        }
        let idx: usize = idx.parse().ok()?;
        Some((*sp, idx, [parse_f64(x)?, parse_f64(y)?, parse_f64(z)?]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(numbers_in("Hello 13, my name is 3.142"), ["13", "3.142"]);
        assert_eq!(
            numbers_in("E = -1.5E-03 eV 2.e+10 .5 7."),
            ["-1.5E-03", "2.e+10", ".5", "7."]
        );
        assert_eq!(numbers_in("v1.2.3"), ["1.2", ".3"]);
        assert_eq!(numbers_in("1.0d0"), ["1.0", "0"]);
        assert_eq!(numbers_in("no numbers *** ."), Vec::<&str>::new());
        assert_eq!(numbers_in("-12"), ["-12"]);
        assert_eq!(numbers_in("1e5 1e1234"), ["1e5", "1e123", "4"]);
    }

    #[test]
    fn keys() {
        assert_eq!(normalise_key("I<3;;semi-colons;;!!!"), "i_3_semi_colons");
        assert_eq!(normalise_key(" Several   words  "), "several_words");
        assert_eq!(normalise_key("A sentence."), "a_sentence");
        assert_eq!(normalise_string(" Several   words  "), "Several words");
    }

    #[test]
    fn banners() {
        assert_eq!(banner_content("****** Title ******", '*'), Some("Title"));
        assert_eq!(banner_content("*****", '*'), Some(""));
        assert_eq!(banner_content("no", '*'), None);
        assert!(is_border("  ***** ", '*'));
        assert!(!is_border("  ", '*'));
    }

    #[test]
    fn atoms() {
        assert!(is_species_token("Si"));
        assert!(is_species_token("N:Tag"));
        assert!(!is_species_token("si"));
        assert!(!is_species_token("Abcd"));
        assert_eq!(
            find_atom_vec3(" x  Mn  12   0.1  -0.2  0.3 x"),
            Some(("Mn", 12, [0.1, -0.2, 0.3]))
        );
        assert_eq!(find_atom_vec3("Mn 1 2 3"), None);
    }
}
