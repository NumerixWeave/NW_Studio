//! Results for the 3D view, read from the raw arrays of a run.
//!
//! A run that can be shown has an index, `view.json`, beside its arrays. It names the mesh or the
//! grid, the steps and the fields, so that nothing here knows one application from another. This
//! side finds the outer surface and reduces a field to one number for each place, because the
//! window has room for a surface but not for a whole mesh.
//!
//! `older` makes the index of a run that has none, from the files of the solvers that it knows. Only
//! that part knows them, and it adds the index and nothing else.

pub mod blender_cache;
pub mod blender_layers;
pub mod deformed;
pub mod facts;
pub mod field;
pub mod index;
pub mod older;
pub mod open;
pub mod recovery;
pub mod strain;
pub mod surface;
pub mod tensor;
mod volumes;

#[cfg(test)]
pub(crate) mod tests;
