//! The way from an agent to the simulation case.
//!
//! An agent program, or a local model, has no tools of its own. It reaches the case tools of
//! NumerixWeave through the [`gate`], which decides what passes, what waits for a click of the
//! user and what is refused. The rules are the same for every agent, and with a closed gate
//! nothing gets through.
//!
//! A [`conversation`] connects one agent with one case and with the window, and keeps its
//! [`history`]. [`table`] lists what can be asked for. [`tools`] runs the case tools. [`door`] is the side
//! that an agent program talks to.
//!
//! An agent that the user has started in a terminal has tools of its own, which no gate can close.
//! It finds Studio at a fixed [`address`] through the [`relay`], sees the tools in [`offer`], and
//! talks with the user in the panel through [`terminal`].

#[cfg(unix)]
pub mod address;
#[cfg(unix)]
pub mod agy;
#[cfg(unix)]
pub mod codex;
pub mod conversation;
pub mod door;
pub mod earlier;
mod experimental;
pub mod gate;
pub mod history;
pub mod local;
pub mod offer;
#[cfg(unix)]
pub mod program;
pub mod relay;
pub mod stand_in;
pub mod table;
#[cfg(unix)]
pub mod terminal;
pub mod tools;
