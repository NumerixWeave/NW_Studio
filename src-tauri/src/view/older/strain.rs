//! Whether the strain in the files of TiFEM is the one of the displacements beside it.
//!
//! The first versions stored no strain for some materials, and for some added up the stress and the
//! strain of all steps. Nothing in the files names the version, but the numbers show it: where the
//! strain follows from the displacements, the stress was computed from the right strain too.

use super::*;
use crate::view::strain::{spread, Kind, Pair};

/// The strain follows from the displacements as a small strain, and as that of Green and Lagrange.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Follows {
    pub small: bool,
    pub green: bool,
}

/// Rows of an array, read one by one.
struct Rows {
    file: File,
    dtype: String,
    width: usize,
}

impl Rows {
    fn open(files: &Files, name: &str, dtype: &str, width: usize) -> Option<Self> {
        Some(Self {
            file: open_inside(files.run, &joined(files.output, name))?,
            dtype: dtype.into(),
            width,
        })
    }

    fn of(files: &Files, entry: &Entry) -> Option<Self> {
        let width = entry.shape[1..].iter().product();
        Self::open(files, &entry.file, &entry.dtype, width)
    }

    fn row(&mut self, at: usize) -> Option<Vec<f64>> {
        let length = bytes_of(&self.dtype, &[self.width])?;
        let first = length.checked_mul(at as u64)?;
        self.file.seek(SeekFrom::Start(first)).ok()?;
        let mut bytes = vec![0; length as usize];
        self.file.read_exact(&mut bytes).ok()?;
        Some(numbers_of(&self.dtype, &bytes))
    }
}

/// Compare the strain of the last step that has one.
pub fn follows(files: &Files, size: &Size, steps: &[Step]) -> Follows {
    compare(files, size, steps).unwrap_or_default()
}

fn compare(files: &Files, size: &Size, steps: &[Step]) -> Option<Follows> {
    let (strain, displacement) = steps.iter().rev().find_map(|step| {
        let strain = step.fields.get("strain").filter(|entry| is_six(entry))?;
        let moved = step.fields.get("displacement")?;
        let is_moved = moved.at == "node" && moved.components == XYZ && moved.is_real();
        is_moved.then_some((strain, moved))
    })?;
    let count = strain.shape[1];
    let element = Element::of(size.vtk_type)?;
    let slopes: Vec<_> = (Rule::of(size.vtk_type, count, None)?.points.iter())
        .map(|point| element.slopes(point.at))
        .collect();
    let [elements, each_has] = size.cells;
    let mut nodes = Rows::open(files, "conn.bin", "int32", each_has)?;
    let mut places = Rows::open(files, "X0.bin", "float32", 3)?;
    let (mut moved, mut stored) = (Rows::of(files, displacement)?, Rows::of(files, strain)?);
    let mut pairs = Vec::new();
    for element in spread(elements) {
        let nodes = nodes.row(element)?;
        let of_nodes = |rows: &mut Rows| -> Option<Vec<[f64; 3]>> {
            let row = |node: &f64| rows.row(*node as usize)?.try_into().ok();
            nodes.iter().map(row).collect()
        };
        let (places, moved) = (of_nodes(&mut places)?, of_nodes(&mut moved)?);
        let stored = stored.row(element)?;
        let stored = stored
            .chunks_exact(6)
            .map(|row| [0, 1, 2, 3, 4, 5].map(|n| row[n]));
        pairs.push(Pair::of(&slopes, &places, &moved, stored)?);
    }
    let agrees = |kind| crate::view::strain::follows(&pairs, kind, 1.);
    Some(Follows {
        small: agrees(Kind::Small),
        green: agrees(Kind::Green),
    })
}
