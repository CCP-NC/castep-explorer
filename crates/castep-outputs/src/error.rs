//! Error, diagnostic and output-envelope types shared by every parser.

use serde::{Deserialize, Serialize};

use crate::parsers::castep::CastepFilters;

/// How serious a [`Diagnostic`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Warning,
    Info,
}

/// A non-fatal problem found while parsing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Diagnostic {
    /// 1-based line number when known.
    pub line: Option<usize>,
    pub severity: Severity,
    pub message: String,
}

impl Diagnostic {
    pub fn warning(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            line,
            severity: Severity::Warning,
            message: message.into(),
        }
    }

    pub fn info(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            line,
            severity: Severity::Info,
            message: message.into(),
        }
    }
}

/// Parsed data together with every non-fatal diagnostic raised on the way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ParseOutput<T> {
    pub data: T,
    pub warnings: Vec<Diagnostic>,
}

impl<T> ParseOutput<T> {
    /// Wrap `data` and `warnings`, applying [`ParseOptions::strict`].
    ///
    /// In strict mode any [`Severity::Warning`] diagnostic becomes
    /// [`ParseError::StrictDiagnostic`]; [`Severity::Info`] diagnostics never do.
    pub fn finish(
        data: T,
        warnings: Vec<Diagnostic>,
        options: &ParseOptions,
    ) -> Result<Self, ParseError> {
        if options.strict {
            if let Some(d) = warnings.iter().find(|d| d.severity == Severity::Warning) {
                return Err(ParseError::StrictDiagnostic {
                    line: d.line,
                    message: d.message.clone(),
                });
            }
        }
        Ok(Self { data, warnings })
    }

    /// Transform the payload, keeping the diagnostics.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> ParseOutput<U> {
        ParseOutput {
            data: f(self.data),
            warnings: self.warnings,
        }
    }
}

/// Options accepted by every parser.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ParseOptions {
    /// If true, any warning is promoted to an `Err(ParseError)`.
    #[serde(default)]
    pub strict: bool,
    /// Sections of a `.castep` file to extract (ignored by other formats).
    /// `None` means [`CastepFilters::HIGH`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "tsify", tsify(type = "string | number"))]
    pub filters: Option<CastepFilters>,
}

/// Fatal parse failures.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("parse error at line {line}: {message}")]
    Syntax { line: usize, message: String },

    #[error("unexpected EOF at line {line}: {message}")]
    UnexpectedEof { line: usize, message: String },

    #[error("unsupported file format: {0}")]
    UnsupportedFormat(String),

    #[error("strict mode error at line {line:?}: {message}")]
    StrictDiagnostic {
        line: Option<usize>,
        message: String,
    },
}
