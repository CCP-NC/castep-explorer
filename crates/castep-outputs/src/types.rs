//! Shared domain types, normalised from the Python `castep_outputs` datatypes.

use serde::{Deserialize, Serialize};

pub type ThreeVector = [f64; 3];
pub type SixVector = [f64; 6];
pub type ThreeByThreeMatrix = [[f64; 3]; 3];
pub type ComplexThreeVector = [Complex; 3];

/// A complex number serialised as `{ re, im }`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
}

/// Unique atom identifier: species label and 1-based index within that species.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct AtomIndex {
    pub species: String,
    pub index: usize,
}

impl AtomIndex {
    pub fn new(species: impl Into<String>, index: usize) -> Self {
        Self {
            species: species.into(),
            index,
        }
    }
}

/// A value attached to one atom. Used instead of tuple-keyed Python dicts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct AtomEntry<T> {
    pub species: String,
    pub index: usize,
    pub value: T,
}

impl<T> AtomEntry<T> {
    pub fn new(atom: AtomIndex, value: T) -> Self {
        Self {
            species: atom.species,
            index: atom.index,
            value,
        }
    }
}
