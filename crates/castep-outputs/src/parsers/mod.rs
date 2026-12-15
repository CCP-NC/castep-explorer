//! Text format parsers, one module per format.

/// Generates the `_str` and `_bytes` convenience wrappers around a
/// `parse_*_reader` function so every text parser has the same three entry points.
macro_rules! text_entry_points {
    ($reader:ident, $str_fn:ident, $bytes_fn:ident, $ty:ty) => {
        /// Parse from an in-memory string.
        pub fn $str_fn(
            input: &str,
            options: &$crate::error::ParseOptions,
        ) -> Result<$crate::error::ParseOutput<$ty>, $crate::error::ParseError> {
            $reader(::std::io::Cursor::new(input.as_bytes()), options)
        }

        /// Parse from an in-memory byte slice.
        pub fn $bytes_fn(
            input: &[u8],
            options: &$crate::error::ParseOptions,
        ) -> Result<$crate::error::ParseOutput<$ty>, $crate::error::ParseError> {
            $reader(::std::io::Cursor::new(input), options)
        }
    };
}
pub(crate) use text_entry_points;

pub mod castep;
pub mod err;
pub mod header;

pub mod bands;
pub mod cell_param;
pub mod md_geom;
pub mod phonon;
pub mod phonon_dos;

pub mod efield;
pub mod elastic;
pub mod epme;
pub mod fmt_grid;
pub mod hug;
pub mod magres;
pub mod tddft;
pub mod ts;
pub mod xrd_sf;
