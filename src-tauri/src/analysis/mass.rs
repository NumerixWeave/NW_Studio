//! The mass at the nodes of elements.
//!
//! The mass of an element goes to its nodes in proportion to the integral of the square of their shape
//! functions, after Hinton, Rock and Zienkiewicz. TiFEM lumps its masses in this way. It keeps the
//! mass of each element, and no node has a negative one.

use std::collections::BTreeMap;
use std::ops::Range;

use super::body::{Body, Group, Inner};
use super::inputs::Inputs;
use super::load::{Loader, CHANGED};
use super::nodal::in_shares;

/// The share of each node in the volume of its element, for elements that follow each other.
fn shares(body: &Body, group: &Group, elements: Range<usize>) -> Vec<f64> {
    let count = group.element.nodes.len();
    let inner = group.rule.points.iter();
    let inner: Vec<Inner> = inner.map(|p| Inner::new(group.element, p)).collect();
    let mut all = vec![0.; elements.len() * count];
    let (mut places, mut slopes) = (Vec::new(), Vec::new());
    for (element, shares) in elements.zip(all.chunks_exact_mut(count)) {
        let nodes = &group.nodes[element * count..][..count];
        places.clear();
        places.extend(nodes.iter().map(|node| body.places[*node as usize]));
        let mut whole = 0.;
        for inner in &inner {
            let volume = inner.place(&places, &mut slopes).map_or(0., f64::abs);
            whole += volume;
            for (share, shape) in shares.iter_mut().zip(&inner.shape) {
                *share += shape * shape * volume;
            }
        }
        let sum: f64 = shares.iter().sum();
        if sum > 0. {
            shares.iter_mut().for_each(|share| *share *= whole / sum);
        }
    }
    all
}

/// Hand over what each element adds to the mass of each of its nodes: element, region, node, mass.
/// `body` is the undeformed one. Eroded elements have no mass any more.
pub fn for_each_mass(
    inputs: &Inputs,
    loader: &Loader,
    body: &mut Body,
    elements: Option<&[u32]>,
    step: u64,
    densities: &BTreeMap<i64, f64>,
    mut take: impl FnMut(u32, i64, usize, f64),
) -> Result<(), String> {
    let rule_of = |cells: &_| inputs.mass_rule(cells);
    loader.for_each_block(body, elements, Some(step), &[], &rule_of, |body, rows| {
        for group in &body.groups {
            let all = in_shares(group, |elements| shares(body, group, elements));
            let mut given = group.nodes.iter().zip(all.iter().flatten());
            for (number, region) in group.numbers.iter().zip(&rows.regions) {
                let density = densities.get(region).ok_or(CHANGED)?;
                for (node, share) in given.by_ref().take(group.element.nodes.len()) {
                    take(*number, *region, *node as usize, density * share);
                }
            }
        }
        Ok(())
    })?;
    Ok(())
}
