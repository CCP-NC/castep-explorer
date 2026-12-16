//! File format enumeration and extension detection.

use serde::{Deserialize, Serialize};

/// Every file format understood by this crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
#[serde(rename_all = "snake_case")]
pub enum FileFormat {
    Bands,
    Castep,
    Cell,
    Param,
    Geom,
    Md,
    Phonon,
    PhononDos,
    Err,
    Magres,
    Elastic,
    Efield,
    Tddft,
    Ts,
    Hug,
    XrdSf,
    Epme,
    DenFmt,
    PotFmt,
    ElfFmt,
    ChdiffFmt,
    CstEsp,
    EpmeBin,
    PdosBin,
}

impl FileFormat {
    /// All 24 formats.
    pub const ALL: [FileFormat; 24] = [
        FileFormat::Bands,
        FileFormat::Castep,
        FileFormat::Cell,
        FileFormat::Param,
        FileFormat::Geom,
        FileFormat::Md,
        FileFormat::Phonon,
        FileFormat::PhononDos,
        FileFormat::Err,
        FileFormat::Magres,
        FileFormat::Elastic,
        FileFormat::Efield,
        FileFormat::Tddft,
        FileFormat::Ts,
        FileFormat::Hug,
        FileFormat::XrdSf,
        FileFormat::Epme,
        FileFormat::DenFmt,
        FileFormat::PotFmt,
        FileFormat::ElfFmt,
        FileFormat::ChdiffFmt,
        FileFormat::CstEsp,
        FileFormat::EpmeBin,
        FileFormat::PdosBin,
    ];

    /// The file extension, without the leading dot.
    pub const fn extension(self) -> &'static str {
        match self {
            FileFormat::Bands => "bands",
            FileFormat::Castep => "castep",
            FileFormat::Cell => "cell",
            FileFormat::Param => "param",
            FileFormat::Geom => "geom",
            FileFormat::Md => "md",
            FileFormat::Phonon => "phonon",
            FileFormat::PhononDos => "phonon_dos",
            FileFormat::Err => "err",
            FileFormat::Magres => "magres",
            FileFormat::Elastic => "elastic",
            FileFormat::Efield => "efield",
            FileFormat::Tddft => "tddft",
            FileFormat::Ts => "ts",
            FileFormat::Hug => "hug",
            FileFormat::XrdSf => "xrd_sf",
            FileFormat::Epme => "epme",
            FileFormat::DenFmt => "den_fmt",
            FileFormat::PotFmt => "pot_fmt",
            FileFormat::ElfFmt => "elf_fmt",
            FileFormat::ChdiffFmt => "chdiff_fmt",
            FileFormat::CstEsp => "cst_esp",
            FileFormat::EpmeBin => "epme_bin",
            FileFormat::PdosBin => "pdos_bin",
        }
    }

    /// Whether the format is a Fortran unformatted binary file.
    pub const fn is_binary(self) -> bool {
        matches!(
            self,
            FileFormat::CstEsp | FileFormat::EpmeBin | FileFormat::PdosBin
        )
    }

    /// Look a format up from a bare extension (case-insensitive, no dot).
    pub fn from_extension(ext: &str) -> Option<FileFormat> {
        FileFormat::ALL
            .into_iter()
            .find(|f| f.extension().eq_ignore_ascii_case(ext))
    }

    /// Detect the format from a file name or path using its final extension.
    pub fn from_filename(name: &str) -> Option<FileFormat> {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let (stem, ext) = base.rsplit_once('.')?;
        if stem.is_empty() {
            return None;
        }
        FileFormat::from_extension(ext)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_all_extensions() {
        for f in FileFormat::ALL {
            let name = format!("/some/dir/seed.{}", f.extension().to_uppercase());
            assert_eq!(FileFormat::from_filename(&name), Some(f), "{name}");
        }
    }

    #[test]
    fn rejects_unknown() {
        assert_eq!(FileFormat::from_filename("seed.txt"), None);
        assert_eq!(FileFormat::from_filename("castep"), None);
        assert_eq!(FileFormat::from_filename(".castep"), None);
        assert_eq!(FileFormat::from_filename("a.dir/castep"), None);
    }

    #[test]
    fn compound_extensions() {
        assert_eq!(
            FileFormat::from_filename("x.phonon_dos"),
            Some(FileFormat::PhononDos)
        );
        assert_eq!(
            FileFormat::from_filename("x.epme_bin"),
            Some(FileFormat::EpmeBin)
        );
        assert_eq!(
            FileFormat::from_filename("x.pdos_bin"),
            Some(FileFormat::PdosBin)
        );
        assert_eq!(
            FileFormat::from_filename("x.xrd_sf"),
            Some(FileFormat::XrdSf)
        );
    }
}
