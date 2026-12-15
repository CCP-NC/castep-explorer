//! Fortran-aware numeric token helpers shared by the hand-written parsers.

/// Parse a float token as written by Fortran (`1.0D+00`, `1.0d0`, `.5`, `+1.`).
///
/// Returns `None` for overflow fields (`*****`), `NaN`/`Infinity` spellings and
/// anything else that is not a plain number.
pub fn parse_f64(tok: &str) -> Option<f64> {
    let tok = tok.trim();
    if tok.is_empty() || tok.starts_with('*') {
        return None;
    }
    let ok_chars = tok
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E' | b'd' | b'D'));
    if !ok_chars {
        return None;
    }
    let v = if tok.bytes().any(|b| matches!(b, b'd' | b'D')) {
        tok.replace(['d', 'D'], "e").parse::<f64>().ok()?
    } else {
        tok.parse::<f64>().ok()?
    };
    v.is_finite().then_some(v)
}

/// Parse an integer token; tolerates a leading `+`.
pub fn parse_usize(tok: &str) -> Option<usize> {
    tok.trim().trim_start_matches('+').parse().ok()
}

pub fn parse_i64(tok: &str) -> Option<i64> {
    tok.trim().trim_start_matches('+').parse().ok()
}

/// Is this token a Fortran overflow marker such as `********`?
pub fn is_overflow(tok: &str) -> bool {
    tok.len() > 1 && tok.bytes().all(|b| b == b'*')
}

/// Parse the first `N` whitespace separated floats from `s`.
pub fn floats_n<const N: usize>(s: &str) -> Option<[f64; N]> {
    let mut out = [0.0; N];
    let mut it = s.split_whitespace();
    for slot in &mut out {
        *slot = parse_f64(it.next()?)?;
    }
    Some(out)
}

/// Parse every whitespace separated token as a float, failing if any is invalid.
pub fn all_floats(s: &str) -> Option<Vec<f64>> {
    s.split_whitespace().map(parse_f64).collect()
}

/// Split a trailing `<-- tag` marker, returning `(payload, tag)`.
pub fn split_tag(line: &str) -> Option<(&str, &str)> {
    let (body, tag) = line.rsplit_once("<--")?;
    Some((body, tag.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fortran_floats() {
        assert_eq!(parse_f64("1.5D+01"), Some(15.0));
        assert_eq!(parse_f64("-2.5d-1"), Some(-0.25));
        assert_eq!(parse_f64(".5"), Some(0.5));
        assert_eq!(parse_f64("7."), Some(7.0));
        assert_eq!(parse_f64("*********"), None);
        assert_eq!(parse_f64("nan"), None);
        assert_eq!(parse_f64("inf"), None);
        assert_eq!(parse_f64(""), None);
    }

    #[test]
    fn tags() {
        assert_eq!(split_tag(" 1 2 3 <-- E"), Some((" 1 2 3 ", "E")));
        assert_eq!(split_tag("no tag"), None);
    }
}
