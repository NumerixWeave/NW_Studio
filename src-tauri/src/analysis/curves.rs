//! A value over all steps: at one place, or of a selection.

use serde::Deserialize;

use super::job::{over_steps, Progress};
use super::selection::{Kind, Selection};
use super::series::{Column, Series};
use super::values::{
    alive, bytes_of, elements_with, for_each_value, length_of, nodes_of, volumes, Limit, Which,
};
use crate::view::field::{Mean, Over, Reduce};
use crate::view::index::{At, Field, Shape, Step};
use crate::view::open::{Opened, Wanted};
use crate::view::tensor::Choice;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Of {
    /// A node or an element, or a cell by its three numbers.
    Place(Vec<usize>),
    Selection(Selection),
    Whole,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asked {
    pub field: String,
    pub reduce: Reduce,
    #[serde(default)]
    pub over: Over,
    /// For a node: the value that is recovered from the integration points around it.
    #[serde(default)]
    pub recovered: bool,
    pub of: Of,
    /// For the share of the volume with a value above it.
    #[serde(default)]
    pub limit: Option<f64>,
}

/// What stays the same in all steps.
struct Task<'a> {
    run: &'a Opened,
    asked: &'a Asked,
    field: &'a Field,
    choice: Choice,
    kind: Kind,
    which: Which,
}

impl<'a> Task<'a> {
    fn new(run: &'a Opened, asked: &'a Asked) -> Result<Self, String> {
        let fields = run.results.steps.iter().map(|step| &step.fields);
        let field = (fields
            .into_iter()
            .find_map(|fields| fields.get(&asked.field)))
        .ok_or_else(|| format!("This run has no field {:?}.", asked.field))?;
        let kind = match field.at == At::Node || asked.recovered {
            true => Kind::Nodes,
            false => Kind::Elements,
        };
        let which = match &asked.of {
            Of::Whole => Which::All,
            Of::Place(place) => Which::Few(vec![number_of(run, kind, place)?]),
            Of::Selection(selection) if selection.of != kind => {
                return Err(match kind {
                    Kind::Nodes => "This field has its values at nodes. Select nodes for it.",
                    Kind::Elements => {
                        "This field has its values in elements. Select elements for it."
                    }
                }
                .into())
            }
            Of::Selection(selection) => {
                let found = run.selected(selection)?;
                if !found.marks.contains(&true) {
                    return Err("Nothing is selected.".into());
                }
                Which::of(found.marks.clone())
            }
        };
        Ok(Self {
            run,
            asked,
            field,
            choice: Choice::new(asked.reduce, field),
            kind,
            which,
        })
    }

    /// The words for the value, as "stress, triaxiality, largest at a point".
    fn name(&self) -> String {
        let measure = self.field.measure.as_deref().unwrap_or_default();
        let over = match self.asked.over {
            _ if self.asked.recovered => "recovered (SPR)",
            _ if self.field.at != At::Point => "",
            Over::Mean => "",
            Over::Largest => "largest at a point",
            Over::Smallest => "smallest at a point",
        };
        let parts = [&self.asked.field, &self.choice.name, measure, over];
        let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        parts.join(", ")
    }

    fn title(&self, of: &str) -> String {
        format!("{}, {of}", self.name())
    }

    fn noun(&self, count: usize) -> &'static str {
        match (self.kind, &self.run.results.shape, count) {
            (Kind::Nodes, _, 1) => "node",
            (Kind::Nodes, ..) => "nodes",
            (_, Shape::Grid(_), 1) => "cell",
            (_, Shape::Grid(_), _) => "cells",
            (_, _, 1) => "element",
            _ => "elements",
        }
    }

    fn start(&self, of: &str, columns: Vec<Column>) -> Series {
        let mut series = Series::new(self.title(of), columns);
        if !self.choice.about.is_empty() {
            series.note(self.choice.about.clone());
        }
        if self.choice.unit.is_none() {
            series.note("The run names no unit.");
        }
        series
    }

    /// The number of integration points whose mean is the value of an element.
    fn points(&self) -> Option<usize> {
        let count = match self.field.at {
            At::Point if self.asked.over == Over::Mean => self.field.values.shape[1],
            _ => 1,
        };
        (count > 1).then_some(count)
    }
}

fn number_of(run: &Opened, kind: Kind, place: &[usize]) -> Result<usize, String> {
    let sizes = match (&run.results.shape, kind) {
        (Shape::Grid(grid), _) => grid.shape.to_vec(),
        (Shape::Mesh(mesh), Kind::Nodes) => vec![mesh.node_count()],
        (Shape::Mesh(mesh), Kind::Elements) => vec![mesh.element_count()],
    };
    if place.len() != sizes.len() || place.iter().zip(&sizes).any(|(at, size)| at >= size) {
        return Err("There is no such place in this field.".into());
    }
    Ok(place
        .iter()
        .zip(sizes)
        .fold(0, |all, (at, size)| all * size + at))
}

/// Bytes that a curve will read, about.
pub(crate) fn size(run: &Opened, asked: &Asked) -> Result<u64, String> {
    let task = Task::new(run, asked)?;
    let results = &run.results;
    let erosion = |step: &Step| results.erosion_array(step.step).map_or(0, length_of);
    // What is read once, and in each step beside the field.
    let (mut once, mut elements, mut others) = (0, 0, 0);
    if let Shape::Mesh(mesh) = &results.shape {
        let all = mesh.cells.iter().map(|cells| length_of(&cells.nodes)).sum();
        let points = length_of(&mesh.points);
        match (&asked.of, task.kind) {
            (Of::Place(_), _) if asked.recovered => {
                elements = all;
                others = points + mesh.element_region.as_ref().map_or(0, length_of);
            }
            (Of::Place(_), Kind::Elements) => {}
            (Of::Place(_), Kind::Nodes) => once = all,
            (_, Kind::Nodes) => (once, elements) = (all, all),
            (_, Kind::Elements) => {
                once = all + points;
                others = results.volumes(task.field).map_or(0, length_of);
            }
        }
    }
    let is_whole = asked.recovered || !matches!(asked.of, Of::Place(_));
    let steps = results.steps.iter();
    let steps = steps.filter(|step| step.fields.contains_key(&asked.field));
    let of_steps = steps.map(|step| {
        let eroded = if is_whole { erosion(step) } else { 0 };
        // The elements of nodes are looked up where the run takes some out.
        let elements = match eroded > 0 || asked.recovered {
            true => elements,
            false => 0,
        };
        let field = bytes_of(results, step.step, &asked.field, &task.which)?;
        Ok(field + eroded + elements + others)
    });
    Ok(once + of_steps.sum::<Result<u64, String>>()?)
}

pub(crate) fn curve(
    run: &Opened,
    asked: &Asked,
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
) -> Result<Series, String> {
    let task = Task::new(run, asked)?;
    if asked.recovered && !task.choice.can_recover {
        return Err("This number jumps between plus and minus, so it is not recovered.".into());
    }
    match &asked.of {
        Of::Place(place) if asked.recovered => at_node(&task, place[0], is_stopped, tell),
        Of::Place(place) => at_place(&task, place, is_stopped, tell),
        _ if asked.recovered => Err(
            "Values are recovered at the nodes of the picture only. Take the raw values of a \
             selection, or the recovered value at one node."
                .into(),
        ),
        _ => of_many(&task, is_stopped, tell),
    }
}

fn at_place(
    task: &Task,
    place: &[usize],
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
) -> Result<Series, String> {
    let (results, asked) = (&task.run.results, task.asked);
    let numbers: Vec<String> = place.iter().map(usize::to_string).collect();
    let of = format!("at {} {}", task.noun(1), numbers.join(", "));
    let columns = vec![Column::new("value", task.choice.unit.clone())];
    let mut gone = 0;
    let mut series = task.start(&of, columns);
    if task.points().is_some() {
        series.note(
            "The value of an element is that of the mean over its integration points, as in the \
             picture.",
        );
    }
    // A node goes with the last of its elements.
    let number = number_of(task.run, task.kind, place)?;
    let says_eroded = |step: &Step| results.erosion_array(step.step).is_some();
    let elements = match (&results.shape, task.kind) {
        (Shape::Mesh(_), Kind::Elements) => vec![number],
        (Shape::Mesh(mesh), Kind::Nodes) if results.steps.iter().any(says_eroded) => {
            elements_with(results, mesh, number)?
        }
        _ => Vec::new(),
    };
    let mut series = over_steps(results, series, is_stopped, tell, |step| {
        if !step.fields.contains_key(&asked.field) {
            return Ok(None);
        }
        let mut is_left = elements.is_empty();
        for element in &elements {
            is_left = is_left || !results.is_eroded(step.step, *element)?;
        }
        if !is_left {
            gone += 1;
            return Ok(Some(Vec::new()));
        }
        let how = (asked.reduce, asked.over);
        let mut found = f64::NAN;
        for_each_value(
            results,
            step.step,
            &asked.field,
            how,
            &task.which,
            |_, x| found = x,
        )?;
        Ok(Some(vec![found]))
    })?;
    if gone > 0 {
        series.note(format!(
            "The {} is eroded in {gone} of the steps, which have no value.",
            task.noun(1)
        ));
    }
    Ok(series)
}

/// The recovered values at a node: one for each region that meets there.
fn at_node(
    task: &Task,
    node: usize,
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
) -> Result<Series, String> {
    let (run, asked) = (task.run, task.asked);
    let at = |step: u64| {
        let wanted = Wanted {
            step,
            field: asked.field.clone(),
            reduce: asked.reduce,
            layer: None,
            cut: None,
            without_eroded: false,
            recovered: true,
            over: Over::Mean,
        };
        run.probe_recovered(&wanted, node)
    };
    let mut steps = run.results.steps.iter();
    let first = steps.find(|step| step.fields.contains_key(&asked.field));
    // What is eroded does not come back, so the first step has all regions.
    let sides = at(first.ok_or("No step has this field.")?.step)?;
    let regions: Vec<Option<i64>> = sides.iter().map(|side| side.region).collect();
    if regions.is_empty() {
        return Err("No element is left at this node, so it has no value.".into());
    }
    let name = |region: &Option<i64>| match region {
        Some(region) => match &run.results.shape {
            Shape::Mesh(mesh) => format!("value in {}", mesh.region_words(*region)),
            Shape::Grid(_) => format!("value in region {region}"),
        },
        None => "value".into(),
    };
    let unit = &task.choice.unit;
    let columns = (regions.iter())
        .map(|region| Column::new(name(region), unit.clone()))
        .collect();
    let mut series = task.start(&format!("at node {node}"), columns);
    series.doubt("A recovered value comes from a fit to the integration points around the node.");
    over_steps(&run.results, series, is_stopped, tell, |step| {
        if !step.fields.contains_key(&asked.field) {
            return Ok(None);
        }
        let sides = at(step.step)?;
        let value = |region: &Option<i64>| {
            let side = sides.iter().find(|side| side.region == *region);
            side.map_or(f64::NAN, |side| side.value)
        };
        Ok(Some(regions.iter().map(value).collect()))
    })
}

/// Sums over the places of one step.
#[derive(Default)]
struct Sums {
    count: usize,
    value: f64,
    weighted: f64,
    weight: f64,
    above: f64,
    /// The value and the number of its place.
    least: (f64, f64),
    greatest: (f64, f64),
}

fn of_many(
    task: &Task,
    is_stopped: impl Fn() -> bool,
    tell: impl Fn(Progress),
) -> Result<Series, String> {
    let (results, asked) = (&task.run.results, task.asked);
    let count = match &task.which {
        Which::All => task.field.values.shape[..places_in(task.field)]
            .iter()
            .product(),
        Which::Marked(marks) => marks.iter().filter(|is_in| **is_in).count(),
        Which::Few(numbers) => numbers.len(),
    };
    let of = match asked.of {
        Of::Whole => format!("of all {count} {}", task.noun(count)),
        _ => format!("of {count} selected {}", task.noun(count)),
    };
    // The cells of a grid all have one volume.
    let volumes = match (&results.shape, task.kind) {
        (Shape::Grid(_), _) => Ok(None),
        (_, Kind::Nodes) => Err("nodes have no volume".to_string()),
        (Shape::Mesh(mesh), _) => volumes(results, mesh, &task.which).map(Some),
    };
    results.go_on()?;
    let volume_of = |number: usize| match &volumes {
        Ok(Some(volumes)) => f64::from(volumes[number]),
        _ => 1.0,
    };
    // A point that only guides a load or a tool, for one.
    let in_elements = match (&results.shape, task.kind) {
        (Shape::Mesh(mesh), Kind::Nodes) => {
            Some(nodes_of(results, mesh, &vec![true; mesh.element_count()])?)
        }
        _ => None,
    };
    let is_loose = |number: usize| in_elements.as_ref().is_some_and(|nodes| !nodes[number]);
    let is_all = matches!(task.which, Which::All);
    let loose = (0..task.field.values.shape[0])
        .filter(|number| is_loose(*number) && task.which.has(*number))
        .count();
    let unit = task.choice.unit.clone();
    let has_mean = !matches!(asked.reduce, Reduce::Invariant(which) if which.jumps());
    let one = task.noun(1);
    let mut columns = Vec::new();
    if has_mean {
        columns.push(Column::new("mean", unit.clone()));
    }
    columns.extend([
        Column::new("least", unit.clone()),
        Column::place(format!("{one} with the least")),
        Column::new("greatest", unit.clone()),
        Column::place(format!("{one} with the greatest")),
    ]);
    if has_mean {
        columns.push(Column::new("sum", unit.clone()));
    }
    let limit = asked.limit.filter(|_| volumes.is_ok());
    let above = limit.map(|limit| Limit::new(limit, task.field));
    if let Some(limit) = limit {
        let unit = unit.filter(|unit| !unit.is_empty());
        let unit = unit.map(|unit| format!(" {unit}")).unwrap_or_default();
        let name = format!("share of the volume above {limit:?}{unit}");
        columns.push(Column::new(name, Some("%".into())));
    }
    let mut series = task.start(&of, columns);
    match (&volumes, task.kind) {
        (Ok(None), _) => series.note("All cells have the same volume."),
        (Ok(Some(_)), _) => series
            .note("The mean is weighted by the volume of each element before any displacement."),
        (Err(_), Kind::Nodes) => series.note("The mean is the plain mean of the nodes."),
        (Err(why), _) => series.doubt(format!(
            "The mean is the plain mean of the elements: {why}."
        )),
    }
    if task.points().is_some() {
        let what = "The value of an element is that of the mean over its integration points";
        match results.mean_of(task.field)? {
            Mean::Weighted => series.note(format!(
                "{what}, weighted by their volumes, as in the picture."
            )),
            Mean::Mixed => series.doubt(format!(
                "{what}, weighted by their volumes. In some elements all points count the same, because \
                 their volumes are not known."
            )),
            _ => series.doubt(format!(
                "{what}. All points count the same, because their volumes are not known."
            )),
        }
    }
    match (asked.limit, &volumes) {
        (Some(_), Err(why)) => series.note(format!("There is no share of the volume: {why}.")),
        (Some(_), Ok(_)) => {
            series.note("A value that equals the limit in seven digits does not count as above it.")
        }
        _ => {}
    }
    if loose > 0 {
        series.note(format!(
            "Nodes that belong to no element {}: {loose}.",
            if is_all { "are left out" } else { "count too" }
        ));
    }
    series.note(match has_mean {
        true => format!("The sum adds one value for each {one}. It is not weighted by volume."),
        false => {
            "There is no mean and no sum, because this number jumps between plus and minus.".into()
        }
    });
    let (mut most_gone, mut most_empty) = (0, 0);
    let mut series = over_steps(results, series, is_stopped, tell, |step| {
        if !step.fields.contains_key(&asked.field) {
            return Ok(None);
        }
        let alive = alive(results, step.step, task.kind)?;
        let mut sums = Sums {
            least: (f64::INFINITY, f64::NAN),
            greatest: (f64::NEG_INFINITY, f64::NAN),
            ..Sums::default()
        };
        let (mut gone, mut empty) = (0, 0);
        let how = (asked.reduce, asked.over);
        for_each_value(
            results,
            step.step,
            &asked.field,
            how,
            &task.which,
            |number, x| {
                if is_all && is_loose(number) {
                    return;
                }
                if alive.as_ref().is_some_and(|alive| !alive[number]) {
                    gone += 1;
                    return;
                }
                if !x.is_finite() {
                    empty += 1;
                    return;
                }
                let volume = volume_of(number);
                sums.count += 1;
                sums.value += x;
                sums.weighted += x * volume;
                sums.weight += volume;
                if above.is_some_and(|limit| limit.is_exceeded_by(x)) {
                    sums.above += volume;
                }
                if x < sums.least.0 {
                    sums.least = (x, number as f64);
                }
                if x > sums.greatest.0 {
                    sums.greatest = (x, number as f64);
                }
            },
        )?;
        most_gone = most_gone.max(gone);
        most_empty = most_empty.max(empty);
        if sums.count == 0 {
            return Ok(Some(Vec::new()));
        }
        let mut row = Vec::new();
        row.extend(has_mean.then_some(sums.weighted / sums.weight));
        row.extend([sums.least.0, sums.least.1, sums.greatest.0, sums.greatest.1]);
        row.extend(has_mean.then_some(sums.value));
        row.extend(limit.map(|_| 100.0 * sums.above / sums.weight));
        Ok(Some(row))
    })?;
    if most_gone > 0 {
        series.note(format!(
            "Eroded {} are left out from the step in which they go, at most {most_gone} of {count}.",
            task.noun(2)
        ));
    }
    if most_empty > 0 {
        series.doubt(format!(
            "Places without a number are left out, at most {most_empty} of {count} in a step."
        ));
    }
    Ok(series)
}

/// How many of the axes of a field say which node, element or cell it is.
fn places_in(field: &Field) -> usize {
    match field.at {
        At::Cell => 3,
        _ => 1,
    }
}
