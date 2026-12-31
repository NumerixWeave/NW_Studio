//! The deformed shape of a mesh, for the picture only. Cuts, surfaces and analyses keep the places of
//! the run, so nothing but the drawn corners moves.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;

use super::facts::{check_quantity, DISPLACEMENT};
use super::field::own;
use super::index::{Field, Mesh, Results, Shape};
use super::open::{with_run, Opened};
use super::surface::Cut;
use crate::analysis::commands::crack_corners;
use crate::analysis::cracks;
use crate::analysis::units::length_in_si;

/// A field that can be the displacement.
#[derive(Debug, PartialEq, Serialize)]
pub struct Displacement {
    pub name: String,
    /// The run says that it is the displacement.
    pub is_named: bool,
    /// Studio can bring it to the unit of the mesh. Else it is taken to have that unit.
    pub has_units: bool,
}

/// The shape that the user has chosen for a picture.
#[derive(Debug, Clone, Deserialize)]
pub struct Moving {
    pub field: String,
    /// 1 for the true size.
    pub factor: f64,
}

/// The faces whose corners move.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Of {
    /// Those of the picture, see [`Opened::faces`].
    Drawn {
        cut: Option<Cut>,
        eroded_in: Option<u64>,
    },
    Cracks {
        asked: cracks::Asked,
        step: u64,
    },
}

/// A field that the run names as anything else, also as something that Studio does not know, moves nothing.
fn can_move(name: &str, field: &Field) -> bool {
    let quantity = field.quantity.as_deref();
    quantity.is_none_or(|quantity| quantity == DISPLACEMENT)
        && check_quantity(DISPLACEMENT, name, field).is_ok()
}

/// None in a run with a grid, whose picture is a layer of cells and has no nodes.
pub(super) fn displacements(results: &Results) -> Vec<Displacement> {
    let Shape::Mesh(mesh) = &results.shape else {
        return Vec::new();
    };
    let mut all: Vec<Displacement> = Vec::new();
    for (name, field) in results.steps.iter().flat_map(|step| &step.fields) {
        // A field is alike in all steps.
        if can_move(name, field) && all.iter().all(|known| known.name != *name) {
            all.push(Displacement {
                name: name.clone(),
                is_named: field.quantity.as_deref() == Some(DISPLACEMENT),
                has_units: in_unit_of(mesh, field).is_some(),
            });
        }
    }
    all
}

/// What a displacement is multiplied by to have the unit of the mesh. `None` when one of the two
/// units is not named, or they differ and Studio does not know one of them.
fn in_unit_of(mesh: &Mesh, field: &Field) -> Option<f64> {
    let name = |unit: &Option<String>| unit.as_deref().map(|unit| unit.trim().to_string());
    let [own, wanted] = [&field.unit, &mesh.length_unit].map(name);
    let (own, wanted) = (own?, wanted?);
    match (length_in_si(&own), length_in_si(&wanted)) {
        (Some(own), Some(wanted)) => Some(own / wanted),
        _ => (own == wanted && !own.is_empty()).then_some(1.0),
    }
}

impl Opened {
    /// How far the corners of some faces move, x, y and z of four for each face, in the unit of the
    /// mesh. `None` when the step does not have the field, or a corner has no usable number.
    pub(super) fn shift(
        &self,
        step: u64,
        name: &str,
        corners: &[[u32; 4]],
    ) -> Result<Option<Vec<f32>>, String> {
        let results = &self.results;
        let known = results.steps.iter().find(|known| known.step == step);
        let Some(field) = known.and_then(|step| step.fields.get(name)) else {
            return Ok(None);
        };
        let mesh = match &results.shape {
            Shape::Mesh(mesh) if can_move(name, field) => mesh,
            _ => {
                return Err(format!(
                    "The field {name:?} is not a displacement of nodes."
                ))
            }
        };
        let factor = in_unit_of(mesh, field).unwrap_or(1.0);
        results.check(&field.values)?;
        let mut nodes: Vec<[f32; 3]> = Vec::with_capacity(mesh.node_count());
        results.for_each_piece(&field.values, 3, |numbers| {
            let rows = numbers.par_chunks_exact(3);
            nodes.par_extend(rows.map(|u| [u[0], u[1], u[2]].map(|x| (x * factor) as f32)));
            Ok(())
        })?;
        let mut shift = vec![0.0_f32; corners.len() * 12];
        let faces = shift.par_chunks_exact_mut(12).zip(corners);
        faces.for_each(|(shift, corners)| {
            for (shift, node) in shift.chunks_exact_mut(3).zip(own(corners)) {
                shift.copy_from_slice(&nodes[node as usize]);
            }
        });
        Ok((shift.par_iter().all(|x| x.is_finite())).then_some(shift))
    }

    /// The length of the longest shift, then the shift. A length that is not a number stands alone:
    /// there is no shift then.
    pub(super) fn shift_bytes(&self, step: u64, name: &str, of: &Of) -> Result<Vec<u8>, String> {
        let shift = match of {
            Of::Drawn { cut, eroded_in } => {
                let (surface, _) = self.drawn_faces(*cut, *eroded_in)?;
                self.shift(step, name, &surface.corners)?
            }
            Of::Cracks { asked, step: at } => {
                self.shift(step, name, &crack_corners(self, asked, *at)?)?
            }
        };
        let Some(shift) = shift else {
            return Ok(f32::NAN.to_le_bytes().to_vec());
        };
        let length = |u: &[f32]| u.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>().sqrt();
        let longest = (shift.par_chunks_exact(3).map(length)).reduce(|| 0.0, f64::max);
        let mut bytes = Vec::with_capacity(4 + shift.len() * 4);
        bytes.extend((longest as f32).to_le_bytes());
        bytes.extend(shift.iter().flat_map(|x| x.to_le_bytes()));
        Ok(bytes)
    }

    /// x, y and z of both ends of each sharp edge of the drawn faces, before the displacement.
    pub(super) fn outline(
        &self,
        cut: Option<Cut>,
        eroded_in: Option<u64>,
    ) -> Result<Vec<u8>, String> {
        let (surface, points) = self.faces(cut, eroded_in)?;
        let ends = surface.sharp_edges(&points).into_iter().flatten();
        let places = ends.flat_map(|node| points[node as usize]);
        Ok(places.flat_map(f32::to_le_bytes).collect())
    }
}

#[tauri::command]
pub async fn view_shift(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    step: u64,
    field: String,
    of: Of,
) -> Result<Response, String> {
    let work = move |run: &Opened| run.shift_bytes(step, &field, &of);
    with_run(app, run_id, Some(version), work)
        .await
        .map(Response::new)
}

#[tauri::command]
pub async fn view_outline(
    app: tauri::AppHandle,
    run_id: String,
    version: String,
    cut: Option<Cut>,
    eroded_in: Option<u64>,
) -> Result<Response, String> {
    let work = move |run: &Opened| run.outline(cut, eroded_in);
    with_run(app, run_id, Some(version), work)
        .await
        .map(Response::new)
}
