//! The drawn faces of a run as files for NW Blender, which it calls a scalar cache.
//!
//! The cache is a folder with `manifest.json` and one NPZ file for each step. Every step has faces
//! of its own, so what is eroded may change from step to step. Values belong to the corners of the
//! triangles, so the value of an element stops at its edge, as in the window.
//!
//! Blender counts places in single precision and has a smallest size for texts. So the part is
//! moved to the origin and scaled to one size, whatever its own place and size are.

use serde_json::{json, Value};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::blender_layers::{self, Layers};
use super::deformed::Moving;
use super::field::Reduce;
use super::index::Shape;
use super::open::{with_run_in, Opened, Views, Wanted};
use super::surface::NONE;
use super::tensor::Choice;

/// What the request for Blender has to know of the files.
#[derive(Debug, PartialEq)]
pub(crate) struct Written {
    /// Of the numbers of all steps. `None` for layers, which have no colours of numbers.
    pub(crate) range: Option<[f32; 2]>,
    /// The middle of the whole part in the run, which is the origin in the files.
    pub(crate) middle: [f64; 3],
    /// Half the diagonal of the whole part in the run, which is 1 in the files.
    pub(crate) size: f64,
    /// Where NW Blender cuts the layers, in the coordinates of the files. `None` for faces, which are
    /// cut already.
    pub(crate) cut: Option<Value>,
    /// For the window: what a limit leaves empty.
    pub notes: Vec<String>,
}

impl Written {
    /// For a part between its lowest and its highest coordinates.
    pub(super) fn around(ends: [[f32; 3]; 2]) -> Self {
        let [low, high] = ends.map(|end| end.map(f64::from));
        let half = [0, 1, 2].map(|axis| (high[axis] - low[axis]) / 2.0);
        let size = half.iter().map(|x| x * x).sum::<f64>().sqrt();
        Self {
            range: None,
            middle: [0, 1, 2].map(|axis| (low[axis] + high[axis]) / 2.0),
            size: if size > 0.0 { size } else { 1.0 },
            cut: None,
            notes: Vec::new(),
        }
    }

    /// Where a coordinate of the run is in the files.
    pub(crate) fn place(&self, axis: usize, x: f64) -> f64 {
        (x - self.middle[axis]) / self.size
    }
}

pub(super) fn file_failed(err: std::io::Error) -> String {
    format!("The files for Blender could not be written: {err}")
}

/// Write the picture of `wanted` in each of `steps`, with the shape that `moving` names. A step whose
/// nodes cannot be moved says so beside its time.
/// Only one step is in memory at a time. `before_step` can end the work. `with_edges` also names the
/// sides of the triangles that are edges of elements; an NW Blender that cannot draw them refuses
/// such files.
pub(super) fn write(
    run: &Opened,
    wanted: &Wanted,
    moving: Option<&Moving>,
    steps: &[u64],
    with_edges: bool,
    folder: &Path,
    mut before_step: impl FnMut(usize) -> Result<(), String>,
) -> Result<Written, String> {
    let Shape::Mesh(_) = &run.results.shape else {
        return Err("Only meshes can be drawn with Blender.".into());
    };
    let first = *steps.first().ok_or("There is no step to draw.")?;
    let field = run.results.field(first, &wanted.field)?;
    let is_at_nodes = wanted.recovered || run.results.is_at_nodes(first, &wanted.field)?;
    let choice = Choice::new(wanted.reduce, field);
    let unit = match &choice.unit {
        Some(unit) => json!({"label": unit, "source": "named by the run"}),
        None => json!({"label": "unknown", "source": "not named by the run"}),
    };
    let mut written = Written::around([[0.0; 3]; 2]);
    let mut range = [f32::INFINITY, f32::NEG_INFINITY];
    let mut bounds = [0.0; 6];
    let (mut frames, mut times) = (Vec::new(), Vec::new());
    for (index, step) in steps.iter().enumerate() {
        before_step(index)?;
        let wanted = Wanted {
            step: *step,
            ..wanted.clone()
        };
        let (surface, points) = run.faces(wanted.cut, wanted.without_eroded.then_some(*step))?;
        let numbers = run.read_numbers(&wanted)?;
        let own = numbers.drawn_range();
        range = [range[0].min(own[0]), range[1].max(own[1])];
        if index == 0 {
            let ends = run.ends(&points)?;
            written = Written::around(ends);
            bounds = std::array::from_fn(|n| {
                let (axis, end) = (n / 2, n % 2);
                written.place(axis, ends[end][axis].into())
            });
        }

        let (mut triangles, mut values, mut edges) = (Vec::new(), Vec::new(), Vec::new());
        for (face, own) in numbers.numbers.chunks_exact(4).enumerate() {
            let is_triangle = surface.corners[face][3] == NONE;
            // The side between the two halves of a square is no edge.
            let halves = [
                ([0, 1, 2], [true, true, is_triangle]),
                ([0, 2, 3], [false, true, true]),
            ];
            for (corners, are_edges) in halves.iter().take(2 - usize::from(is_triangle)) {
                if with_edges {
                    edges.extend(are_edges.map(|is_edge| [u8::from(is_edge)]));
                }
                triangles.extend(corners.map(|corner| (4 * face + corner) as i32));
                values.extend(corners.map(|corner| own[corner]));
            }
        }
        let count = triangles.len() / 3;
        let mut vertices = surface.places(&points);
        let shift = match moving {
            Some(moving) => run.shift(*step, &moving.field, &surface.corners)?,
            None => None,
        };
        let is_still = moving.is_some() && shift.is_none();
        if let (Some(moving), Some(shift)) = (moving, shift) {
            for (x, by) in vertices.iter_mut().zip(shift) {
                *x = (f64::from(*x) + moving.factor * f64::from(by)) as f32;
            }
        }
        for (n, x) in vertices.iter_mut().enumerate() {
            *x = written.place(n % 3, f64::from(*x)) as f32;
            // What has moved can lie outside of the part before the displacement.
            if moving.is_some() {
                let ends = &mut bounds[2 * (n % 3)..][..2];
                ends[0] = f64::min(ends[0], f64::from(*x));
                ends[1] = f64::max(ends[1], f64::from(*x));
            }
        }
        let name = format!("{index}.npz");
        frames.push(json!({
            "index": index, "file": name, "vertices": vertices.len() / 3, "triangles": count,
        }));
        let mut arrays = vec![
            (
                "vertices",
                npy(
                    "<f4",
                    [vertices.len() / 3, 3],
                    vertices.iter().map(|x| x.to_le_bytes()),
                ),
            ),
            (
                "triangles",
                npy("<i4", [count, 3], triangles.iter().map(|x| x.to_le_bytes())),
            ),
            (
                "values",
                npy("<f4", [count, 3], values.iter().map(|x| x.to_le_bytes())),
            ),
        ];
        if with_edges {
            arrays.push(("element_edges", npy("|b1", [count, 3], edges.into_iter())));
        }
        write_file(&folder.join(name), &arrays)?;
        let known = run.results.steps.iter().find(|known| known.step == *step);
        let still = if is_still { ", not deformed" } else { "" };
        // Blender prints this between "time" and "(source units)".
        times.push(match known.and_then(|known| known.time) {
            Some(time) => format!("of step {step}{still}: {}", json!(rounded(time))),
            None => format!("of step {step}{still}: not named"),
        });
    }
    if range[0] > range[1] {
        // There is no number at all. The window takes the same range then.
        range = [0.0, 1.0];
    }
    written.range = Some(range);
    let mut manifest = json!({
        "schema_version": 1,
        "mode": "surface",
        "association": if is_at_nodes { "POINT" } else { "CELL" },
        "field": wanted.field,
        "component": match wanted.reduce {
            Reduce::Component(place) => place.to_string(),
            Reduce::Length => "magnitude".into(),
            Reduce::Mises => "0".into(),
            // Not as `derived`: Blender takes that for the stress of von Mises.
            Reduce::Invariant(_) => choice.name,
        },
        "range": range,
        "bounds": bounds,
        "field_unit": unit,
        "frame_count": frames.len(),
        "frames": frames,
        "times": times,
    });
    if wanted.reduce == Reduce::Mises {
        manifest["derived"] = json!({"quantity": "von Mises stress"});
    }
    std::fs::write(folder.join("manifest.json"), manifest.to_string()).map_err(file_failed)?;
    Ok(written)
}

/// What a picture is made of.
#[derive(Debug)]
pub(crate) enum What {
    /// The faces that the window shows. `with_edges` as in [`write`].
    Faces { wanted: Wanted, with_edges: bool },
    /// The elements beyond two limits, with the names of the two colours.
    Layers(Layers, [&'static str; 2]),
}

impl What {
    pub(crate) fn write(
        &self,
        run: &Opened,
        moving: Option<&Moving>,
        steps: &[u64],
        folder: &Path,
        before_step: impl FnMut(usize) -> Result<(), String>,
    ) -> Result<Written, String> {
        match self {
            Self::Faces { wanted, with_edges } => {
                write(run, wanted, moving, steps, *with_edges, folder, before_step)
            }
            Self::Layers(layers, colours) => {
                blender_layers::write(run, layers, moving, steps, *colours, folder, before_step)
            }
        }
    }
}

/// Write the cache of a run, named by its id and version. Closing `views` ends the work.
pub(crate) async fn write_for(
    views: fn(&tauri::AppHandle) -> &Views,
    app: tauri::AppHandle,
    (run_id, version): (String, String),
    (what, moving, steps): (What, Option<Moving>, Vec<u64>),
    folder: PathBuf,
    before_step: impl FnMut(usize) -> Result<(), String> + Send + 'static,
) -> Result<Written, String> {
    with_run_in(views, app, run_id, Some(version), move |run| {
        what.write(run, moving.as_ref(), &steps, &folder, before_step)
    })
    .await
}

/// A time with seven digits. A run adds up its time steps, which leaves digits that say nothing.
pub(super) fn rounded(time: f64) -> f64 {
    format!("{time:.6e}").parse().unwrap_or(time)
}

/// The same for a folder with results, without the window.
#[cfg(test)]
pub(crate) fn write_folder(
    views: &Views,
    results: &Path,
    what: &What,
    steps: &[u64],
    folder: &Path,
    before_step: impl FnMut(usize) -> Result<(), String>,
) -> Result<Written, String> {
    what.write(&*views.open(results)?, None, steps, folder, before_step)
}

pub(super) fn write_file(file: &Path, arrays: &[(&str, Vec<u8>)]) -> Result<(), String> {
    (File::create(file).and_then(|mut file| write_npz(&mut file, arrays))).map_err(file_failed)
}

/// An array of NumPy with so many rows and columns.
pub(super) fn npy<const N: usize>(
    kind: &str,
    [rows, columns]: [usize; 2],
    numbers: impl Iterator<Item = [u8; N]>,
) -> Vec<u8> {
    let mut header =
        format!("{{'descr': '{kind}', 'fortran_order': False, 'shape': ({rows}, {columns}), }}");
    // The numbers begin at a multiple of 64 bytes, after ten bytes and a line end.
    let padding = (64 - (header.len() + 11) % 64) % 64;
    header.push_str(&" ".repeat(padding));
    header.push('\n');
    let mut bytes = Vec::with_capacity(10 + header.len() + rows * columns * N);
    bytes.extend(b"\x93NUMPY\x01\x00");
    bytes.extend((header.len() as u16).to_le_bytes());
    bytes.extend(header.as_bytes());
    bytes.extend(numbers.flatten());
    bytes
}

/// A ZIP archive without compression. The largest surface that is drawn stays far below the 4 GB
/// that this form allows.
fn write_npz(file: &mut impl Write, arrays: &[(&str, Vec<u8>)]) -> std::io::Result<()> {
    let mut directory = Vec::new();
    let mut at = 0_u32;
    for (name, bytes) in arrays {
        let name = format!("{name}.npy");
        let size = bytes.len() as u32;
        // Version 2.0, no flags, stored, 1 January 1980.
        let mut about = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
        for number in [crc32fast::hash(bytes), size, size] {
            about.extend(number.to_le_bytes());
        }
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0; 2]);
        file.write_all(b"PK\x03\x04")?;
        file.write_all(&about)?;
        file.write_all(name.as_bytes())?;
        file.write_all(bytes)?;
        directory.extend(b"PK\x01\x02\x14\x00");
        directory.extend(&about);
        directory.extend([0; 10]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
        at += 30 + name.len() as u32 + size;
    }
    file.write_all(&directory)?;
    let count = (arrays.len() as u16).to_le_bytes();
    file.write_all(b"PK\x05\x06\0\0\0\0")?;
    file.write_all(&[count, count].concat())?;
    file.write_all(&(directory.len() as u32).to_le_bytes())?;
    file.write_all(&at.to_le_bytes())?;
    file.write_all(&[0; 2])
}
