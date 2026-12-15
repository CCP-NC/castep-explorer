//! Blocks of other CASTEP files embedded in a `.castep` file by the test harness
//! (`<BEGIN bands> ... <END bands>`), enabled by [`CastepFilters::TEST_EXTRA_DATA`].

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::block::Block;
use super::{CastepFilters, Ctx};
use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::parsers::bands::{parse_bands_str, BandsData};
use crate::parsers::efield::{parse_efield_str, EfieldData};
use crate::parsers::elastic::{parse_elastic_str, ElasticData};
use crate::parsers::err::{parse_err_str, ErrData};
use crate::parsers::fmt_grid::{
    parse_chdiff_fmt_str, parse_den_fmt_str, parse_elf_fmt_str, parse_pot_fmt_str, GridData,
};
use crate::parsers::hug::{parse_hug_str, HugData};
use crate::parsers::phonon_dos::{parse_phonon_dos_str, PhononDosData};
use crate::parsers::xrd_sf::{parse_xrd_sf_str, XrdSfData};
use crate::reader::LineReader;

/// Parsed contents of embedded files, keyed by file kind.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ExternalFiles {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bands: Option<BandsData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hug: Option<HugData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phonon_dos: Option<PhononDosData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub efield: Option<EfieldData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xrd_sf: Option<XrdSfData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elf_fmt: Option<GridData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chdiff_fmt: Option<GridData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pot_fmt: Option<GridData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub den_fmt: Option<GridData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elastic: Option<ElasticData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err: Option<ErrData>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ExternalSections {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_files: Option<ExternalFiles>,
}

const KINDS: [&str; 11] = [
    "bands",
    "hug",
    "phonon_dos",
    "efield",
    "xrd_sf",
    "elf_fmt",
    "chdiff_fmt",
    "pot_fmt",
    "den_fmt",
    "elastic",
    "err",
];

/// `<BEGIN kind>` -> `kind`. The special `<BEGIN 0001.err>` form maps to `err`.
fn begin_kind(line: &str) -> Option<&'static str> {
    let t = line.trim();
    let inner = t.strip_prefix("<BEGIN ")?.strip_suffix('>')?;
    if let Some(k) = KINDS.iter().find(|k| **k == inner) {
        return Some(k);
    }
    let stem = inner.strip_suffix(".err")?;
    (!stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit())).then_some("err")
}

impl ExternalSections {
    pub(super) fn handle<R: BufRead>(
        &mut self,
        line: &str,
        r: &mut LineReader<R>,
        ctx: &Ctx,
    ) -> Result<bool, ParseError> {
        let Some(kind) = begin_kind(line) else {
            return Ok(false);
        };
        let end_tag = line.trim().replacen("<BEGIN", "<END", 1);
        let Some(mut block) = Block::read_until(r, line, |l| l.trim() == end_tag, 1, false)? else {
            return Ok(true);
        };
        if !ctx.wants(CastepFilters::TEST_EXTRA_DATA) {
            return Ok(true);
        }
        block.remove_bounds(1, 1);
        let mut text = block.lines.join("\n");
        text.push('\n');
        let opts = ParseOptions::default();
        let files = self
            .external_files
            .get_or_insert_with(ExternalFiles::default);

        fn take<T>(
            res: Result<ParseOutput<T>, ParseError>,
            block: &Block,
            r: &mut LineReader<impl BufRead>,
            kind: &str,
        ) -> Option<T> {
            match res {
                Ok(out) => {
                    for w in out.warnings {
                        r.warn_at(block.line_no(w.line.unwrap_or(0)), w.message);
                    }
                    Some(out.data)
                }
                Err(e) => {
                    r.warn_at(block.start_line, format!("embedded {kind} block: {e}"));
                    None
                }
            }
        }

        match kind {
            "bands" => files.bands = take(parse_bands_str(&text, &opts), &block, r, kind),
            "hug" => files.hug = take(parse_hug_str(&text, &opts), &block, r, kind),
            "phonon_dos" => {
                files.phonon_dos = take(parse_phonon_dos_str(&text, &opts), &block, r, kind);
            }
            "efield" => files.efield = take(parse_efield_str(&text, &opts), &block, r, kind),
            "xrd_sf" => files.xrd_sf = take(parse_xrd_sf_str(&text, &opts), &block, r, kind),
            "elf_fmt" => files.elf_fmt = take(parse_elf_fmt_str(&text, &opts), &block, r, kind),
            "chdiff_fmt" => {
                files.chdiff_fmt = take(parse_chdiff_fmt_str(&text, &opts), &block, r, kind);
            }
            "pot_fmt" => files.pot_fmt = take(parse_pot_fmt_str(&text, &opts), &block, r, kind),
            "den_fmt" => files.den_fmt = take(parse_den_fmt_str(&text, &opts), &block, r, kind),
            "elastic" => files.elastic = take(parse_elastic_str(&text, &opts), &block, r, kind),
            _ => files.err = take(parse_err_str(&text, &opts), &block, r, kind),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsers::castep::parse_castep_str;

    fn extra() -> ParseOptions {
        ParseOptions {
            filters: Some(CastepFilters::TEST_EXTRA_DATA),
            ..Default::default()
        }
    }

    #[test]
    fn embedded_hug_and_err_blocks() {
        let text = "<BEGIN hug>\n  0.990000000000       36.31531287        0.41888602        0.15771481  <-- cTPE\n<END hug>\n\
<BEGIN 0001.err>\nbad thing\nCurrent trace stack:\n castep\n<END 0001.err>\n";
        let out = parse_castep_str(text, &extra()).unwrap();
        let files = out.data[0].external.external_files.as_ref().unwrap();
        assert_eq!(files.hug.as_ref().unwrap().compression, [0.99]);
        let err = files.err.as_ref().unwrap();
        assert_eq!(err.message, "bad thing");
        assert_eq!(err.stack, ["castep"]);
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn filtered_by_default_and_truncation_warns() {
        let text = "<BEGIN hug>\n 0.99 1.0 2.0 3.0 <-- cTPE\n<END hug>\n";
        let out = parse_castep_str(text, &ParseOptions::default()).unwrap();
        assert!(out.data.is_empty());
        let out = parse_castep_str("<BEGIN hug>\n 0.99\n", &extra()).unwrap();
        assert!(!out.warnings.is_empty());
        assert!(out.data.is_empty());
    }
}
