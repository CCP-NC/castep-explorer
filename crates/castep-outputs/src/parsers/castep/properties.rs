//! TODO: properties sections of `.castep` files.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::Ctx;
use crate::error::ParseError;
use crate::reader::LineReader;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct PropertySections {}

impl PropertySections {
    /// Try to recognise a section starting at `line`; if so consume it (reading
    /// further lines from `r` as needed) and return `Ok(true)`.
    pub(super) fn handle<R: BufRead>(
        &mut self,
        _line: &str,
        _r: &mut LineReader<R>,
        _ctx: &Ctx,
    ) -> Result<bool, ParseError> {
        Ok(false)
    }
}
