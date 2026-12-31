//! Numbers that an engineer computes from the results of a run: curves over time, forces, energies,
//! fracture.
//!
//! The mechanics works on a [`body::Body`], some or all elements of a mesh in memory, so that it can
//! be tested without files. Reading a body from a run is apart from it. Two types go through all
//! analyses: a [`selection::Selection`] says what a number is taken over, and a [`series::Series`]
//! has the numbers of all steps with what one has to know about them.

mod asks;
pub mod body;
pub mod commands;
pub mod compare;
mod compared;
mod containing;
mod crack_tables;
pub mod cracks;
pub mod curves;
pub mod energies;
pub mod far_crack;
mod fits;
pub mod follow;
pub mod forces;
pub mod fracture;
mod front_error;
pub mod inputs;
pub mod job;
pub mod load;
pub mod mass;
pub mod mesh_error;
pub mod nodal;
mod orders;
pub mod outline;
mod paths;
pub mod question;
pub mod selection;
pub mod series;
pub mod sharp_crack;
pub mod solid;
pub(crate) mod solver_tables;
pub mod toughness;
pub mod units;
pub(crate) mod values;
mod window;

#[cfg(test)]
mod tests;
