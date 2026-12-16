//! `.md` and `.geom` files: a `BEGIN header` block followed by one blank-line
//! separated frame per MD or geometry-optimisation step.
//!
//! Frames are produced lazily by [`MdGeomIter`], which reads one frame at a
//! time from a single reused line buffer. [`parse_md_geom_reader`] collects
//! every frame.

use std::collections::BTreeMap;
use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{Diagnostic, ParseError, ParseOptions, ParseOutput};
use crate::num::{all_floats, parse_f64, parse_usize, split_tag};
use crate::reader::LineReader;
use crate::types::{AtomIndex, ThreeByThreeMatrix, ThreeVector};

/// One ion's data within a single MD or geometry-optimisation frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MdGeomIon {
    /// Species label as written in the file (e.g. `Si`, `N:Tag`).
    pub species: String,
    /// 1-based index of this ion within its species.
    pub index: usize,
    /// Position in Bohr (`R` tag). Absent if the tag was missing or unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<ThreeVector>,
    /// Velocity in Bohr/aut (`V` tag). Absent if the tag was missing or unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity: Option<ThreeVector>,
    /// Force in Ha/Bohr (`F` tag). Absent if the tag was missing or unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<ThreeVector>,
}

/// Data for one MD or geometry-optimisation step.
///
/// Every field is optional because a truncated or non-standard frame may omit it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct MdGeomFrame {
    /// Elapsed time of the step, as written in the file (the untagged line).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<f64>,
    /// Energies (`E` tag). Three values (total, potential, kinetic) in `.md`
    /// files and two in `.geom` files, in file order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy: Option<Vec<f64>>,
    /// Instantaneous temperature (`T` tag), as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Hydrostatic pressure (`P` tag), as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure: Option<f64>,
    /// Current cell vectors (`h` tag), one row per lattice vector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lattice_vectors: Option<ThreeByThreeMatrix>,
    /// Current cell velocities (`hv` tag), one row per lattice vector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lattice_velocity: Option<ThreeByThreeMatrix>,
    /// Current stress tensor (`S` tag), as written in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stress: Option<ThreeByThreeMatrix>,
    /// Convergence flags (`c` tag in `.geom` files, e.g. `0 F F F F <-- c`),
    /// typically `[energy, force, displacement, stress]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converged: Option<Vec<bool>>,
    /// Per-ion data in order of first appearance in the frame.
    pub ions: Vec<MdGeomIon>,
}

/// Lazy frame iterator over a `.md` or `.geom` file.
///
/// Construction reads the optional header; each call to [`Iterator::next`]
/// reads and returns exactly one frame. After an `Err` or the end of the
/// input the iterator returns `None` forever.
pub struct MdGeomIter<R: BufRead> {
    reader: LineReader<R>,
    header: Option<String>,
    done: bool,
}

impl<R: BufRead> MdGeomIter<R> {
    /// Wrap `reader` and read the optional `BEGIN header` block.
    ///
    /// Fails only if a `BEGIN header` block is never closed by `END header`.
    pub fn new(reader: R) -> Result<Self, ParseError> {
        let mut reader = LineReader::new(reader);
        let header = read_header(&mut reader)?;
        Ok(Self {
            reader,
            header,
            done: false,
        })
    }

    /// Text of the header block (lines between the markers, trimmed), or `None`
    /// if the file has no header.
    pub fn header(&self) -> Option<&str> {
        self.header.as_deref()
    }

    /// Take the diagnostics raised so far, leaving none behind.
    pub fn take_warnings(&mut self) -> Vec<Diagnostic> {
        self.reader.take_warnings()
    }

    /// 1-based number of the last line read.
    pub fn line_number(&self) -> usize {
        self.reader.line_number()
    }

    fn read_frame(&mut self) -> Result<Option<MdGeomFrame>, ParseError> {
        let mut acc = FrameAcc::default();
        let mut complete = false;
        loop {
            let entry = match self.reader.next_line()? {
                None => break,
                Some(line) => Entry::parse(line),
            };
            if let Entry::Blank = entry {
                if acc.lines > 0 {
                    complete = true;
                    break;
                }
                continue;
            }
            if let Some(message) = acc.add(entry) {
                self.reader.warn(message);
            }
        }
        if !complete && acc.lines == 0 {
            return Ok(None);
        }
        let (frame, messages) = acc.finish();
        for message in messages {
            self.reader.warn(message);
        }
        if complete {
            return Ok(Some(frame));
        }
        self.reader.warn("truncated md/geom frame at end of file");
        if frame.time.is_some() && frame.lattice_vectors.is_some() {
            Ok(Some(frame))
        } else {
            self.reader
                .warn("dropped incomplete frame: time and lattice_vectors are required");
            Ok(None)
        }
    }
}

impl<R: BufRead> Iterator for MdGeomIter<R> {
    type Item = Result<MdGeomFrame, ParseError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        match self.read_frame() {
            Ok(Some(frame)) => Some(Ok(frame)),
            Ok(None) => {
                self.done = true;
                None
            }
            Err(e) => {
                self.done = true;
                Some(Err(e))
            }
        }
    }
}

/// Read the optional header. Leaves the reader positioned at the first frame line.
fn read_header<R: BufRead>(reader: &mut LineReader<R>) -> Result<Option<String>, ParseError> {
    enum Head {
        Eof,
        Begin,
        Other,
    }
    let head = loop {
        match reader.next_line()? {
            None => break Head::Eof,
            Some(line) if line.trim().is_empty() => continue,
            Some(line) => {
                break if line.contains("BEGIN header") {
                    Head::Begin
                } else {
                    Head::Other
                };
            }
        }
    };
    match head {
        Head::Eof => Ok(None),
        Head::Begin => {
            let mut lines = Vec::new();
            loop {
                match reader.next_line()? {
                    None => {
                        return Err(reader.eof_error(
                            "Unexpected end of file in md/geom header (missing 'END header')",
                        ))
                    }
                    Some(line) if line.contains("END header") => break,
                    Some(line) => lines.push(line.to_owned()),
                }
            }
            if let Some(next) = reader.peek_line()? {
                if next.trim().is_empty() {
                    reader.next_line()?;
                }
            }
            Ok(Some(lines.join("\n").trim().to_owned()))
        }
        Head::Other => {
            reader.warn("Non-standard md/geom file: missing header.");
            reader.unread();
            Ok(None)
        }
    }
}

/// Parse a complete `.md` or `.geom` file into its frames.
///
/// Fails if no frame can be read at all. The header is not part of the output;
/// use [`MdGeomIter`] to access it.
pub fn parse_md_geom_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<Vec<MdGeomFrame>>, ParseError> {
    let mut iter = MdGeomIter::new(reader)?;
    let mut frames = Vec::new();
    for frame in &mut iter {
        frames.push(frame?);
    }
    if frames.is_empty() {
        return Err(ParseError::Syntax {
            line: iter.line_number(),
            message: "Invalid or empty md/geom file.".to_owned(),
        });
    }
    ParseOutput::finish(frames, iter.take_warnings(), options)
}

super::text_entry_points!(
    parse_md_geom_reader,
    parse_md_geom_str,
    parse_md_geom_bytes,
    Vec<MdGeomFrame>
);

/// One classified line of a frame.
enum Entry {
    Blank,
    /// The untagged timestep line.
    Time(f64),
    /// `<numbers> <-- TAG` for a frame-level tag.
    Tag {
        tag: String,
        values: Vec<f64>,
    },
    /// `<species> <index> x y z <-- TAG` for a per-ion tag.
    Ion {
        species: String,
        index: usize,
        tag: String,
        value: ThreeVector,
    },
    /// `<step> <T|F>... <-- c` convergence flags line in `.geom` files.
    Convergence {
        step: Option<f64>,
        flags: Vec<bool>,
    },
    /// A line that could not be read; the message becomes a warning.
    Invalid(String),
}

fn parse_fortran_bool(token: &str) -> Option<bool> {
    match token {
        "T" | "t" | ".TRUE." | ".true." | ".T." | ".t." => Some(true),
        "F" | "f" | ".FALSE." | ".false." | ".F." | ".f." => Some(false),
        _ => None,
    }
}

impl Entry {
    fn parse(line: &str) -> Self {
        if line.trim().is_empty() {
            return Self::Blank;
        }
        let Some((body, tag)) = split_tag(line) else {
            return match line.split_whitespace().next().and_then(parse_f64) {
                Some(time) => Self::Time(time),
                None => Self::Invalid(format!("unrecognised md/geom line: {}", line.trim())),
            };
        };
        let Some(tag) = tag.split_whitespace().next() else {
            return Self::Invalid(format!("missing tag name in line: {}", line.trim()));
        };
        let tokens: Vec<&str> = body.split_whitespace().collect();
        if tag == "c" {
            let (step, flag_tokens) = match tokens.first().and_then(|t| parse_f64(t)) {
                Some(n) => (Some(n), &tokens[1..]),
                None => (None, tokens.as_slice()),
            };
            let flags: Option<Vec<bool>> =
                flag_tokens.iter().map(|t| parse_fortran_bool(t)).collect();
            return match flags {
                Some(flags) if step.is_some() || !flags.is_empty() => {
                    Self::Convergence { step, flags }
                }
                _ => Self::Invalid(format!(
                    "could not read convergence flags in line: {}",
                    line.trim()
                )),
            };
        }
        if let [species, index, x, y, z] = tokens.as_slice() {
            if let (None, Some(index), Some(x), Some(y), Some(z)) = (
                parse_f64(species),
                parse_usize(index),
                parse_f64(x),
                parse_f64(y),
                parse_f64(z),
            ) {
                return Self::Ion {
                    species: (*species).to_owned(),
                    index,
                    tag: tag.to_owned(),
                    value: [x, y, z],
                };
            }
        }
        match all_floats(body) {
            Some(values) if !values.is_empty() => Self::Tag {
                tag: tag.to_owned(),
                values,
            },
            _ => Self::Invalid(format!("could not read numbers in line: {}", line.trim())),
        }
    }
}

/// Accumulates the lines of one frame.
#[derive(Default)]
struct FrameAcc {
    /// Number of non-blank lines accepted so far.
    lines: usize,
    time: Option<f64>,
    energy: Option<Vec<f64>>,
    temperature: Option<f64>,
    pressure: Option<f64>,
    h: Vec<ThreeVector>,
    hv: Vec<ThreeVector>,
    s: Vec<ThreeVector>,
    converged: Option<Vec<bool>>,
    ions: Vec<MdGeomIon>,
    ion_slots: BTreeMap<AtomIndex, usize>,
}

impl FrameAcc {
    /// Add one non-blank entry, returning a warning message if it was unusable.
    fn add(&mut self, entry: Entry) -> Option<String> {
        self.lines += 1;
        match entry {
            Entry::Blank => None,
            Entry::Invalid(message) => Some(message),
            Entry::Time(time) => {
                if self.time.is_some() {
                    return Some("unexpected untagged line in frame ignored".to_owned());
                }
                self.time = Some(time);
                None
            }
            Entry::Convergence { step, flags } => {
                if self.time.is_none() {
                    self.time = step;
                }
                if !flags.is_empty() {
                    let repeated = self.converged.is_some();
                    self.converged = Some(flags);
                    if repeated {
                        return Some("repeated 'c' tag in frame; keeping the last".to_owned());
                    }
                }
                None
            }
            Entry::Tag { tag, values } => self.add_tag(&tag, &values),
            Entry::Ion {
                species,
                index,
                tag,
                value,
            } => self.add_ion(species, index, &tag, value),
        }
    }

    fn add_tag(&mut self, tag: &str, values: &[f64]) -> Option<String> {
        match tag {
            "E" => {
                if self.energy.is_some() {
                    return Some("repeated 'E' tag in frame; keeping the last".to_owned());
                }
                self.energy = Some(values.to_vec());
                None
            }
            "T" => set_scalar(&mut self.temperature, values, "T"),
            "P" => set_scalar(&mut self.pressure, values, "P"),
            "h" => push_row(&mut self.h, values, "h"),
            "hv" => push_row(&mut self.hv, values, "hv"),
            "S" => push_row(&mut self.s, values, "S"),
            other => Some(format!("unknown frame tag '<-- {other}' ignored")),
        }
    }

    fn add_ion(
        &mut self,
        species: String,
        index: usize,
        tag: &str,
        value: ThreeVector,
    ) -> Option<String> {
        if !matches!(tag, "R" | "V" | "F") {
            return Some(format!("unknown per-atom tag '<-- {tag}' ignored"));
        }
        let key = AtomIndex::new(species, index);
        let slot = match self.ion_slots.get(&key) {
            Some(&slot) => slot,
            None => {
                let slot = self.ions.len();
                self.ions.push(MdGeomIon {
                    species: key.species.clone(),
                    index,
                    position: None,
                    velocity: None,
                    force: None,
                });
                self.ion_slots.insert(key, slot);
                slot
            }
        };
        let ion = self.ions.get_mut(slot)?;
        let field = match tag {
            "R" => &mut ion.position,
            "V" => &mut ion.velocity,
            _ => &mut ion.force,
        };
        *field = Some(value);
        None
    }

    fn finish(self) -> (MdGeomFrame, Vec<String>) {
        let mut messages = Vec::new();
        let lattice_vectors = matrix(self.h, "h", &mut messages);
        let lattice_velocity = matrix(self.hv, "hv", &mut messages);
        let stress = matrix(self.s, "S", &mut messages);
        let frame = MdGeomFrame {
            time: self.time,
            energy: self.energy,
            temperature: self.temperature,
            pressure: self.pressure,
            lattice_vectors,
            lattice_velocity,
            stress,
            converged: self.converged,
            ions: self.ions,
        };
        (frame, messages)
    }
}

fn set_scalar(slot: &mut Option<f64>, values: &[f64], name: &str) -> Option<String> {
    match values {
        [value] => {
            let repeated = slot.is_some();
            *slot = Some(*value);
            repeated.then(|| format!("repeated '{name}' tag in frame; keeping the last"))
        }
        _ => Some(format!(
            "expected one value for '{name}', found {}; ignored",
            values.len()
        )),
    }
}

fn push_row(rows: &mut Vec<ThreeVector>, values: &[f64], name: &str) -> Option<String> {
    match values {
        [a, b, c] => {
            rows.push([*a, *b, *c]);
            None
        }
        _ => Some(format!(
            "expected three values for '{name}', found {}; ignored",
            values.len()
        )),
    }
}

fn matrix(
    rows: Vec<ThreeVector>,
    name: &str,
    messages: &mut Vec<String>,
) -> Option<ThreeByThreeMatrix> {
    if rows.is_empty() {
        return None;
    }
    let found = rows.len();
    match <[ThreeVector; 3]>::try_from(rows) {
        Ok(m) => Some(m),
        Err(_) => {
            messages.push(format!("'{name}' needs 3 rows, found {found}; ignored"));
            None
        }
    }
}
