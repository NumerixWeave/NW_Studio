//! Whether the forces tell the order of the integration points.
//!
//! A wrong order usually leaves a force at nodes without a load. Not always: when the stress is the same
//! along one direction, as in bending, the forces of a wrong order cancel at these nodes too and still
//! give another moment. So the other orders are tried as well, until a step shows that they are wrong.

use super::forces::{Found, Trial, Work};
use super::inputs::{Inputs, Stress};
use super::nodal::{Check, Nodal};
use super::series::{Series, Status};
use crate::elements::Rule;
use crate::view::index::Cells;

/// Elements of a kind that have the same order for the same reason, so that they are right or wrong
/// together.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Alike {
    kind: u8,
    order: &'static str,
    /// By the run or the user.
    is_named: bool,
    is_of_run: bool,
}

impl Alike {
    fn new(inputs: &Inputs, cells: &Cells, points: usize) -> Result<Self, String> {
        let named = inputs.order(cells, points);
        Ok(Self {
            kind: cells.vtk_type,
            order: inputs.rule(cells, points)?.name,
            is_named: named.is_some(),
            is_of_run: named.is_some() && named == cells.point_order.as_deref(),
        })
    }
}

/// Another order for some elements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Order {
    of: Alike,
    to: &'static str,
}

impl Order {
    /// The points of some elements when this order is tried.
    pub fn rule(
        order: Option<Self>,
        inputs: &Inputs,
        cells: &Cells,
        points: usize,
    ) -> Result<Rule, String> {
        let of = Alike::new(inputs, cells, points)?;
        let other = order.filter(|order| order.of == of);
        let other = other.and_then(|order| Rule::of(of.kind, points, Some(order.to)));
        other.map_or_else(|| inputs.rule(cells, points), Ok)
    }
}

/// What the steps so far say about an order that is not the one in use.
#[derive(Debug, Clone, Copy)]
enum Seen {
    Untried,
    /// The nodes balance with it, and the numbers are the same.
    Same,
    /// The nodes do not balance with it.
    Wrong,
    /// The nodes balance with it, and the numbers are other ones, by this part.
    Differs {
        step: u64,
        by: f64,
    },
}

#[derive(Debug, Default)]
pub struct Orders {
    all: Vec<(Order, Seen)>,
    /// The forces in the last step for which a better order was looked for.
    tried: f64,
}

impl Orders {
    pub fn new(inputs: &Inputs, stress: Option<&Stress>) -> Result<Self, String> {
        let mut all: Vec<(Order, Seen)> = Vec::new();
        let points = stress.map_or(0, |stress| stress.points);
        for cells in inputs.mesh.cells.iter().filter(|_| points > 0) {
            let of = Alike::new(inputs, cells, points)?;
            for to in Rule::names(of.kind, points).filter(|name| *name != of.order) {
                let order = Order { of, to };
                if all.iter().all(|(known, _)| *known != order) {
                    all.push((order, Seen::Untried));
                }
            }
        }
        Ok(Self { all, tried: 0. })
    }

    /// Try the other orders in a step. The answer is one with which the nodes balance, when they do not
    /// now. `apart` says by which part the numbers of another order are other ones.
    pub fn look(
        &mut self,
        work: &Work,
        step: u64,
        check: Check,
        apart: impl Fn(&Found, &Nodal) -> Option<f64>,
    ) -> Result<Option<&'static str>, String> {
        let is_open = |(_, seen): &&mut (Order, Seen)| !matches!(seen, Seen::Wrong);
        let mut open = self.all.iter_mut().filter(is_open);
        if let Some(most) = check.failed_with() {
            // One step is enough for this, but a tiny force may be only the rest of an iteration.
            if most <= 10. * self.tried {
                return Ok(None);
            }
            self.tried = most;
            for (order, _) in open {
                let left = work.at_step(step, &Trial::of(*order))?.0.check.left();
                if left.is_some_and(|left| left.is_small()) {
                    return Ok(Some(order.to));
                }
            }
        } else if check.left().is_some() {
            open.try_for_each(|(order, seen)| {
                if matches!(seen, Seen::Differs { .. }) {
                    return Ok(());
                }
                let (found, nodal) = work.at_step(step, &Trial::of(*order))?;
                *seen = match (found.check.failed_with(), apart(&found, &nodal)) {
                    (Some(_), _) => Seen::Wrong,
                    (None, Some(by)) => Seen::Differs { step, by },
                    (None, None) => Seen::Same,
                };
                Ok::<_, String>(())
            })?;
        }
        Ok(None)
    }

    /// Say in the table what is not certain. True when an order was assumed on which the numbers
    /// depend. `what` are these numbers, and `status` is that of the forces.
    pub fn tell(&self, status: Status, what: &str, series: &mut Series) -> bool {
        let mut is_assumed = false;
        for (order, seen) in &self.all {
            let (now, to) = (order.of.order, order.to);
            let taken = format!(
                "The run does not name the order of the integration points, so Studio took {now:?}"
            );
            let is_answer = order.of.is_named && !order.of.is_of_run;
            if is_answer && order.of.kind == 13 && !matches!(seen, Seen::Wrong) {
                series.explain(format!(
                    "The order {now:?} of the integration points in the wedges is your answer. The check \
                     of the forces hardly ever tells it from the other one, so it does not confirm it."
                ));
            }
            match (seen, order.of.is_named) {
                (Seen::Differs { step, by }, true) => series.explain(format!(
                    "The check cannot confirm the order {now:?} of the integration points: the nodes \
                     balance with {to:?} too, and {what} then differ by {:.1} % in step {step}.",
                    100. * by
                )),
                (Seen::Differs { step, by }, false) => {
                    is_assumed = true;
                    series.explain(format!(
                        "{taken}. The nodes balance with {to:?} too, and {what} then differ by {:.1} % in \
                         step {step}. Name the order.",
                        100. * by
                    ));
                }
                (Seen::Wrong, false) => {
                    series.note(format!("{taken}. With {to:?} the nodes do not balance."))
                }
                (Seen::Same, false) if status < Status::Unchecked => {
                    series.note(format!("{taken}. With {to:?} {what} are the same."))
                }
                (Seen::Same | Seen::Untried, false) => {
                    is_assumed = true;
                    series.explain(format!("{taken}. Nothing could confirm it."));
                }
                (_, true) => {}
            }
        }
        is_assumed
    }
}
