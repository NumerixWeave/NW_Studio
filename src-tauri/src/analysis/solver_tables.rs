//! Tables that the solver writes beside its fields: energies, and forces on node sets, with a row for
//! every step and not only for the saved ones. A program may still be writing them, and anybody may have
//! changed them, so nothing about their form is taken on trust.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read};

use super::body::length;
use super::inputs::Inputs;
use super::job::{listed, Job};
use super::series::{split, Column, Notes, Series, Status};
use super::units::{Kind, Units};
use crate::view::facts::{DISPLACEMENT, STRESS};
use crate::view::index::{Results, Step};

pub const ENERGIES: &str = "energies";
pub const REACTIONS: &str = "reactions";
/// Bytes of a table: enough for a million steps with ten columns.
const MAX_TABLE: u64 = 256 << 20;
const MAX_HEAD: u64 = 1 << 20;
/// More rows than this say nothing more in a chart, and cost time in the window.
const MAX_ROWS: usize = 2000;
/// Curves in one chart of the window.
const MAX_CURVES: usize = 6;
/// The part of the greatest number by which another one may differ before the table says so beside its status.
pub const SMALL: f64 = 0.01;
/// A part of the greatest force or displacement of all node sets that counts as none.
const NOTHING: f64 = 1e-3;
const AXES: [&str; 3] = ["x", "y", "z"];

/// The numbers of a table. A cell without a number is NaN.
#[derive(Debug, Default)]
pub struct Table {
    names: Vec<String>,
    /// One for each name.
    columns: Vec<Vec<f64>>,
    /// They rise.
    pub steps: Vec<u64>,
    pub times: Vec<f64>,
    notes: Vec<String>,
    /// Rows are missing, or were left out.
    doubts: Vec<String>,
}

fn names_of(line: &str) -> Vec<String> {
    split(line.trim_start_matches('\u{feff}').trim_end(), ',')
}

/// The names of the columns, for which only the first line is read.
fn head(results: &Results, table: &str) -> Result<Vec<String>, String> {
    let (file, name) = results.table(table)?;
    let mut line = Vec::new();
    BufReader::new(file.take(MAX_HEAD))
        .read_until(b'\n', &mut line)
        .map_err(|e| format!("The file {name:?} cannot be read: {e}"))?;
    match line.ends_with(b"\n") {
        true => Ok(names_of(&String::from_utf8_lossy(&line))),
        false => Err(format!("The file {name:?} has no complete first line.")),
    }
}

/// The node sets whose forces a table has. Names can have underscores.
fn sets_in(names: &[String]) -> Vec<String> {
    let has = |set: &str, end: &str| names.iter().any(|name| *name == format!("{set}_{end}"));
    let sets = names.iter().filter_map(|name| name.strip_suffix("_Rx"));
    let sets = sets.filter(|set| !set.is_empty() && has(set, "Ry") && has(set, "Rz"));
    sets.map(String::from).collect()
}

/// The node sets with forces of the solver. None of them when the table cannot be read.
pub fn sets(results: &Results) -> Vec<String> {
    match results.has_table(REACTIONS) {
        true => head(results, REACTIONS)
            .map(|names| sets_in(&names))
            .unwrap_or_default(),
        false => Vec::new(),
    }
}

/// Why a table cannot be shown, as far as its first line tells.
pub fn check(results: &Results, table: &str) -> Result<(), String> {
    let names = head(results, table)?;
    let is_there = match table {
        REACTIONS => !sets_in(&names).is_empty(),
        _ => names.iter().any(|name| known(name).is_some()),
    };
    match is_there {
        true => Ok(()),
        false => Err(format!(
            "The table of the {table} has no column that Studio knows."
        )),
    }
}

pub fn size(results: &Results, table: &str) -> Result<u64, String> {
    let (file, _) = results.table(table)?;
    file.metadata()
        .map(|data| data.len())
        .map_err(|e| e.to_string())
}

impl Table {
    pub fn read(results: &Results, table: &str) -> Result<Self, String> {
        let (file, name) = results.table(table)?;
        let mut bytes = Vec::new();
        file.take(MAX_TABLE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("The file {name:?} cannot be read: {e}"))?;
        if bytes.len() as u64 > MAX_TABLE {
            return Err(format!(
                "The file {name:?} has more than {} MB, which is too much for Studio.",
                MAX_TABLE >> 20
            ));
        }
        Self::parse(&String::from_utf8_lossy(&bytes), &name, &|| results.go_on())
    }

    fn parse(
        text: &str,
        name: &str,
        go_on: &dyn Fn() -> Result<(), String>,
    ) -> Result<Self, String> {
        // A line without an end may stop within a number, which would look like another number.
        let (whole, rest) = text.rsplit_once('\n').unwrap_or(("", text));
        let mut lines = whole.lines();
        let names = names_of(lines.next().unwrap_or_default());
        let place = |wanted: &str| {
            let found = names.iter().position(|name| name == wanted);
            found.ok_or_else(|| format!("The table {name:?} has no column {wanted:?}."))
        };
        let (step_at, time_at) = (place("step")?, place("time")?);
        let mut all = Self {
            columns: vec![Vec::new(); names.len()],
            ..Self::default()
        };
        if !rest.trim().is_empty() {
            all.notes.push(format!(
                "The last line of {name:?} has no end yet and is left out: the run may still be writing."
            ));
        }
        let (mut unread, mut empty) = (Vec::new(), 0);
        let mut again: Option<(u64, usize)> = None;
        let mut row = Vec::new();
        for (number, line) in lines.enumerate() {
            if number % 100_000 == 0 {
                go_on()?;
            }
            if line.trim().is_empty() {
                continue;
            }
            row.clear();
            let cells = line.split(',');
            row.extend(cells.map(|cell| cell.trim().trim_matches('"').parse().unwrap_or(f64::NAN)));
            let step = row.get(step_at).copied().unwrap_or(f64::NAN);
            let time = row.get(time_at).copied().unwrap_or(f64::NAN);
            let is_step = step >= 0. && step.fract() == 0. && step < 9e15;
            if row.len() != names.len() || !is_step || !time.is_finite() {
                // The first line has the names.
                unread.push(number as u64 + 2);
                continue;
            }
            let step = step as u64;
            // A run that goes on from an earlier step computes the later ones again.
            let kept = all.steps.partition_point(|known| *known < step);
            if kept < all.steps.len() {
                let count = again.map_or(0, |(_, count)| count) + all.steps.len() - kept;
                again = Some((step, count));
                all.steps.truncate(kept);
                all.times.truncate(kept);
                all.columns.iter_mut().for_each(|one| one.truncate(kept));
            }
            all.steps.push(step);
            all.times.push(time);
            for (column, value) in all.columns.iter_mut().zip(&row) {
                let is_number = value.is_finite();
                empty += usize::from(!is_number);
                column.push(if is_number { *value } else { f64::NAN });
            }
        }
        if all.steps.is_empty() {
            return Err(format!("The table {name:?} has no complete row yet."));
        }
        if let Some((step, count)) = again {
            all.notes.push(format!(
                "The run has begun again at step {step}. {count} earlier rows of {name:?} for the steps \
                 from there on are left out."
            ));
        }
        if !unread.is_empty() {
            all.doubts.push(format!(
                "{} of {name:?} cannot be read and {} left out, the first in line {}.",
                match unread.len() {
                    1 => "One row".into(),
                    count => format!("{count} rows"),
                },
                if unread.len() == 1 { "is" } else { "are" },
                unread[0]
            ));
        }
        if empty > 0 {
            all.doubts.push(format!(
                "Cells of {name:?} without a number stay empty: {empty}."
            ));
        }
        let ends = all.steps.windows(2);
        let gaps: Vec<u64> = ends
            .filter(|two| two[1] != two[0] + 1)
            .map(|two| two[0] + 1)
            .collect();
        if !gaps.is_empty() {
            all.doubts.push(format!(
                "{name:?} has no row for {} and maybe more after each.",
                listed(&gaps)
            ));
        }
        all.names = names;
        Ok(all)
    }

    pub fn column(&self, name: &str) -> Option<&[f64]> {
        let place = self.names.iter().position(|known| known == name)?;
        Some(&self.columns[place])
    }

    /// The row of a saved step. `None` also when the table has another time for it, because then it is
    /// from another run.
    pub fn row_of(&self, step: &Step) -> Option<usize> {
        let row = self.steps.binary_search(&step.step).ok()?;
        let own = self.times[row];
        let is_same = |time: f64| (time - own).abs() <= 1e-6 * own.abs().max(time.abs());
        step.time.is_none_or(is_same).then_some(row)
    }

    /// There are steps between the saved ones, or before them when work counts from the start.
    pub fn is_finer_than(&self, saved: &[u64], is_from_start: bool) -> bool {
        let of = |step: u64| self.steps.partition_point(|known| *known < step);
        let has_before = is_from_start && saved.first().is_some_and(|first| of(*first) > 0);
        has_before || saved.windows(2).any(|two| of(two[1]) > of(two[0]) + 1)
    }

    fn tell(&self, series: &mut Series) {
        self.notes.iter().for_each(|note| series.note(note));
        self.doubts.iter().for_each(|doubt| series.doubt(doubt));
    }

    /// Rows for the window: all, or evenly spaced ones with those of the saved steps, and those with the
    /// least and the greatest number of each column, so that no peak is lost.
    fn into_series(self, mut series: Series, columns: Vec<Vec<f64>>, saved: &[Step]) -> Series {
        let count = self.steps.len();
        let mut kept: BTreeSet<usize> = (0..count).step_by(count.div_ceil(MAX_ROWS)).collect();
        if kept.len() < count {
            kept.insert(count - 1);
            kept.extend(saved.iter().filter_map(|step| self.row_of(step)));
            for column in &columns {
                let mut rows = (0..count).filter(|row| column[*row].is_finite());
                let ends = rows.next().map(|first| {
                    rows.fold([first; 2], |[least, most], row| {
                        let least = if column[row] < column[least] {
                            row
                        } else {
                            least
                        };
                        let most = if column[row] > column[most] {
                            row
                        } else {
                            most
                        };
                        [least, most]
                    })
                });
                kept.extend(ends.into_iter().flatten());
            }
            series.note(format!(
                "{} of {count} rows are here: evenly spaced ones, those of the saved steps, and those with \
                 the least and the greatest numbers. The file in the folder of the run has all.",
                kept.len()
            ));
        }
        for row in kept {
            let values: Vec<f64> = columns.iter().map(|column| column[row]).collect();
            series
                .rows
                .push(series.row(self.steps[row], Some(self.times[row]), &values));
        }
        self.tell(&mut series);
        series.finish()
    }
}

/// The name of an energy for the user, and whether it is drawn at first.
fn known(name: &str) -> Option<(&'static str, bool)> {
    Some(match name {
        "kinetic" => ("kinetic energy, solver", true),
        "internal" => ("internal work, solver", true),
        "plastic" => ("plastic work, solver", true),
        "eroded" => ("energy that went with eroded elements, solver", true),
        "external_work" => ("work of all forces from outside, solver", true),
        "hourglass" => ("work against hourglass shapes, solver", false),
        "constraint_loss" => ("kinetic energy lost at held nodes, solver", false),
        "time_integration" => ("energy added by the time integration, solver", false),
        "balance_error" => ("balance error, solver", false),
        _ => return None,
    })
}

fn sum_of(columns: &[&[f64]]) -> Vec<f64> {
    (0..columns[0].len())
        .map(|row| columns.iter().map(|column| column[row]).sum())
        .collect()
}

/// Kinetic energy and internal work, with what eroded elements took along.
pub fn total(table: &Table) -> Option<Vec<f64>> {
    let mut all = vec![table.column("kinetic")?, table.column("internal")?];
    all.extend(table.column("eroded"));
    Some(sum_of(&all))
}

/// The greatest size among some numbers.
pub fn greatest<'a>(numbers: impl IntoIterator<Item = &'a f64>) -> f64 {
    let sizes = numbers.into_iter().map(|x| x.abs());
    sizes.filter(|x| x.is_finite()).fold(0., f64::max)
}

fn percent(part: f64) -> String {
    format!("{:.2} %", 100. * part)
}

/// The energies of the solver at every step.
pub fn energies(inputs: &Inputs, job: &Job) -> Result<Series, String> {
    check(inputs.results, ENERGIES)?;
    let table = Table::read(inputs.results, ENERGIES)?;
    if (job.is_stopped)() {
        return Err("Stopped.".into());
    }
    let mut units = Units::default();
    let energy = units.add(Kind::Energy, inputs.unit_of_table(Kind::Energy));
    let (factor, unit) = (units.factor(energy), units.name("J"));
    let mut found: Vec<(Column, Vec<f64>)> = Vec::new();
    let mut unknown = Vec::new();
    let mut drawn = 0;
    for (name, numbers) in table.names.iter().zip(&table.columns) {
        if matches!(name.as_str(), "step" | "time") {
            continue;
        }
        let Some((words, is_drawn)) = known(name) else {
            unknown.push(format!("{name:?}"));
            continue;
        };
        drawn += usize::from(is_drawn);
        let column = Column::new(words, unit.clone()).drawn(is_drawn);
        found.push((column, numbers.iter().map(|x| factor * x).collect()));
    }
    if let Some(total) = total(&table) {
        let name = "total: kinetic energy and internal work, solver";
        let column = Column::new(name, unit).drawn(drawn < MAX_CURVES);
        found.push((column, total.iter().map(|x| factor * x).collect()));
    }
    let (columns, numbers): (Vec<Column>, Vec<Vec<f64>>) = found.into_iter().unzip();
    let mut series = Series::new("energies of the whole part, from the solver", columns);
    series.status = Status::FromFile;
    let most = greatest(numbers.iter().flatten());
    let part = |name: &str| {
        let own = greatest(table.column(name)?) * factor;
        Some(own / most).filter(|part| part.is_finite())
    };
    if let Some(part) = part("balance_error") {
        let words = format!(
            "The solver's own balance misses up to {part:.1e} of the greatest energy. It is the balance \
             of the discrete equations and does not judge the mesh or the size of the steps."
        );
        match part > SMALL {
            true => series.doubt(words),
            false => series.note(words),
        }
    }
    for (name, what) in [
        ("time_integration", "The time integration adds"),
        ("hourglass", "The work against hourglass shapes has"),
    ] {
        if let Some(part) = part(name).filter(|part| *part > SMALL) {
            series.explain(format!(
                "{what} up to {} of the greatest energy, which is not of the material.",
                percent(part)
            ));
        }
    }
    let mut notes = Notes::default();
    notes.add(
        "The numbers are those of the solver for every step, as totals from the start of the run.",
    );
    notes.add(what_internal(&table));
    if table.column("external_work").is_some() {
        notes.add("Work of forces from outside is that of loads and pressures, and of supports that move.");
    }
    if !unknown.is_empty() {
        notes.add(format!(
            "Columns that Studio does not know are left out: {}.",
            unknown.join(", ")
        ));
    }
    units.note("Energies", &mut notes);
    series.add_notes(notes);
    if let Some(stated) = inputs.stated(decides_unit) {
        series.explain(stated);
    }
    Ok(table.into_series(series, numbers, &inputs.results.steps))
}

/// Answers about these quantities can decide the factor of a table, see [`Inputs::unit_of_table`].
fn decides_unit(key: &str) -> bool {
    matches!(key, STRESS | DISPLACEMENT)
}

/// What the force of a node set is in the table of the solver.
pub const OF_SUPPORTS: &str =
    "The force of the solver is that of supports only, also of those that are moved: loads on these nodes are not in it.";

pub fn what_internal(table: &Table) -> String {
    let mut words =
        "The internal work of the solver is that of all forces of the elements together: elastic, \
        plastic and damage work, and that of cohesive forces and hourglass control."
            .to_string();
    // Without this column a solver can have left the work in its sum.
    if table.column("eroded").is_some() {
        words += " Of eroded elements it has nothing any more.";
    }
    words
}

/// The force on a node set at every step, over the time or against its mean displacement along an axis.
pub fn reaction(
    inputs: &Inputs,
    set: &str,
    along: Option<usize>,
    job: &Job,
) -> Result<Series, String> {
    let table = Table::read(inputs.results, REACTIONS)?;
    if (job.is_stopped)() {
        return Err("Stopped.".into());
    }
    let force = force_in(&table, set)
        .ok_or_else(|| format!("The table of the solver has no force on the node set {set:?}."))?;
    let moved: Option<Vec<&[f64]>> = (AXES.iter())
        .map(|axis| table.column(&format!("{set}_u{axis}")))
        .collect();
    let mut units = Units::default();
    let of_force = units.add(Kind::Force, inputs.unit_of_table(Kind::Force));
    let of_length = units.add(Kind::Displacement, inputs.unit_of_table(Kind::Displacement));
    let scaled = |place: usize, numbers: &[f64]| -> Vec<f64> {
        let factor = units.factor(place);
        numbers.iter().map(|x| factor * x).collect()
    };
    let name_of_force =
        |axis: usize| format!("force of supports on the body, {}, solver", AXES[axis]);
    let name_of_way = |axis: usize| format!("mean displacement, {}, solver", AXES[axis]);
    let mut series = Series::new(String::new(), Vec::new());
    let mut numbers = Vec::new();
    let mut add = |column: Column, own: Vec<f64>| {
        series.columns.push(column);
        numbers.push(own);
    };
    let mut notes = Notes::default();
    let is_free = is_free(&table, set, along);
    let title = match along {
        Some(axis) => {
            let moved = moved.ok_or_else(|| {
                format!("The table of the solver has no displacement of the node set {set:?}.")
            })?;
            let (way, force) = (
                scaled(
                    of_length,
                    moved.get(axis).ok_or("The axes are x, y and z.")?,
                ),
                scaled(of_force, force[axis]),
            );
            let is_from_start = table.steps[0] == 0;
            let area = area_below(&way, &force, is_from_start);
            add(Column::new(name_of_way(axis), units.name("m")), way);
            add(
                Column::new(name_of_force(axis), units.name("N")).drawn(true),
                force,
            );
            let name = format!("work of this force along {}", AXES[axis]);
            add(Column::new(name, units.name("J")), area);
            notes.add(match is_from_start {
                true => {
                    "The work is the area below the curve over every step, from no force and no \
                         displacement before the first one."
                }
                false => {
                    "The table does not begin with the first step, so the work counts from its \
                          first row."
                }
            });
            notes.add(
                "The work holds when all nodes of the set move alike along this axis. Otherwise a \
                 force on some of them does not go with the mean displacement.",
            );
            format!(
                "force on the node set {set:?} against its displacement along {}",
                AXES[axis]
            )
        }
        None => {
            for (axis, own) in force.iter().enumerate() {
                let column = Column::new(name_of_force(axis), units.name("N"));
                add(column.drawn(true), scaled(of_force, own));
            }
            let sizes = (0..table.steps.len()).map(|row| length(force.map(|own| own[row])));
            let sizes: Vec<f64> = sizes.collect();
            let name = "force of supports on the body, size, solver";
            add(Column::new(name, units.name("N")), scaled(of_force, &sizes));
            for (axis, own) in moved.iter().flatten().enumerate() {
                let column = Column::new(name_of_way(axis), units.name("m"));
                add(column, scaled(of_length, own));
            }
            format!("force on the node set {set:?}, from the solver")
        }
    };
    series.title = title;
    series.across = along.map(|_| 0);
    series.status = Status::FromFile;
    if is_free {
        series.explain(format!(
            "The force is about zero although the nodes move{}, so no support holds them there. {OF_SUPPORTS} \
             For the force of a load, select these nodes and take the force on the selected nodes. It \
             has the saved steps only, and can be drawn against a curve of the displacement.",
            along.map_or(String::new(), |axis| format!(" along {}", AXES[axis]))
        ));
    }
    notes.add(format!(
        "The numbers are those of the solver for every step. {OF_SUPPORTS} In a dynamic run mass times \
         acceleration of these nodes is part of it."
    ));
    units.note("Forces and displacements", &mut notes);
    series.add_notes(notes);
    if let Some(stated) = inputs.stated(decides_unit) {
        series.explain(stated);
    }
    Ok(table.into_series(series, numbers, &inputs.results.steps))
}

/// A set moves along some axes, and no support holds it there.
fn is_free(table: &Table, set: &str, along: Option<usize>) -> bool {
    let most = |set: &str, kind: char, along: Option<usize>| {
        let axes = (0..3).filter(|axis| along.is_none_or(|along| along == *axis));
        let columns = axes.filter_map(|axis| table.column(&format!("{set}_{kind}{}", AXES[axis])));
        greatest(columns.flatten())
    };
    let sets = sets_in(&table.names);
    let of_all = |kind: char| {
        let all = sets.iter().map(|set| most(set, kind, None));
        all.fold(0., f64::max)
    };
    most(set, 'u', along) > NOTHING * of_all('u') && most(set, 'R', along) <= NOTHING * of_all('R')
}

/// x, y and z of the force on a node set.
pub fn force_in<'a>(table: &'a Table, set: &str) -> Option<[&'a [f64]; 3]> {
    let of = |axis: &str| table.column(&format!("{set}_R{axis}"));
    Some([of("x")?, of("y")?, of("z")?])
}

/// Up to each row, going straight from row to row. After a cell without a number there is none.
fn area_below(across: &[f64], up: &[f64], is_from_start: bool) -> Vec<f64> {
    let mut before = match is_from_start {
        true => (0., 0.),
        false => (across[0], up[0]),
    };
    let mut area = 0.;
    let of_row = |(x, y): (&f64, &f64)| {
        area += (x - before.0) * (y + before.1) / 2.;
        before = (*x, *y);
        area
    };
    across.iter().zip(up).map(of_row).collect()
}

/// What Studio and the solver say about the same, at the saved steps.
pub struct Pair {
    pub name: String,
    pub unit: Option<String>,
    /// The step, Studio's number and that of the solver.
    pub rows: Vec<(u64, f64, f64)>,
    /// What a difference is a part of. Without it, the greatest number of the solver.
    pub most: Option<f64>,
    /// Why they can differ, said when they do.
    pub why: String,
    /// Both must be the same but for the reasons in `why`. Otherwise a difference is no sign of an error.
    pub is_same: bool,
}

/// Two numbers that differ by less are the same: fields have single precision.
const SAME: f64 = 1e-5;

/// Put the comparisons below a table. Differences that one has to know stand beside the status.
pub fn compare(series: &mut Series, pairs: Vec<Pair>) {
    for pair in pairs {
        let mut rows = pair.rows;
        rows.retain(|(_, own, other)| own.is_finite() && other.is_finite());
        let Some(last) = rows.last().copied() else {
            continue;
        };
        let most = greatest(rows.iter().map(|(_, _, other)| other));
        let most = pair.most.unwrap_or(most);
        let way = |(_, own, other): &(u64, f64, f64)| (own - other).abs();
        let far = rows.iter().max_by(|a, b| way(a).total_cmp(&way(b)));
        let far = far.copied().unwrap_or(last);
        // Without any size there is nothing to be a part of.
        let part = match way(&far) == 0. {
            true => 0.,
            false => way(&far) / most,
        };
        if part > SMALL && pair.is_same {
            series.explain(format!(
                "{}: Studio and the solver differ by up to {} of the greatest number, in step {}. {}",
                pair.name,
                percent(part),
                far.0,
                pair.why
            ));
        }
        series.compared.push(super::series::Compared {
            name: pair.name,
            unit: pair.unit,
            step: last.0,
            own: last.1,
            solver: last.2,
            part: Some(part).filter(|part| part.is_finite()),
            part_step: far.0,
            why: match part > SAME {
                true => pair.why,
                false => String::new(),
            },
            is_same: pair.is_same,
        });
    }
}

/// What the run could have had from its solver, as one sentence or none.
pub fn hint(results: &Results, is_of_forces: bool) -> Option<String> {
    let has_field = |quantity: &str| {
        let mut fields = results.steps.iter().flat_map(|step| step.fields.values());
        fields.any(|field| field.quantity.as_deref() == Some(quantity))
    };
    // Applications of NumerixWeave share the names of these requests, but not all of them offer them.
    let is_known = matches!(results.made_by.as_deref(), Some("tiprpo"));
    let (what, keys) = match is_of_forces {
        true if !results.has_table(REACTIONS) && !has_field(crate::view::facts::INTERNAL_FORCE) => (
            "The solver has written no forces of its own for this run. With them the forces of supports \
             are known at every step, and Studio can compare its own.",
            "\"output.reactions\" with the names of node sets, and \"internal_force\" in \
             \"output.fields\"",
        ),
        false if !results.has_table(ENERGIES) => (
            "The solver has written no energies of its own for this run. They count every step, not only \
             the saved ones, and Studio can compare its own.",
            "\"output.energies: true\", and \"work_density\" and \"plastic_work_density\" in \
             \"output.fields\"",
        ),
        _ => return None,
    };
    Some(match is_known {
        true => format!(
            "{what} An application of NumerixWeave that offers them needs in the case: {keys}."
        ),
        false => format!("{what} Some programs write them on request."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Table, String> {
        Table::parse(text, "a.csv", &|| Ok(()))
    }

    #[test]
    fn a_line_without_an_end_is_no_row() {
        let table = parse("step,time,internal\r\n0,0.1,1.0\r\n1,0.2,2.0\r\n2,0.3,12").unwrap();
        assert_eq!(table.steps, [0, 1]);
        assert_eq!(table.column("internal").unwrap(), [1., 2.]);
        assert!(table.notes[0].contains("no end yet"), "{:?}", table.notes);
        assert!(table.doubts.is_empty());
        let only_names = parse("step,time,internal\r\n0,0.");
        assert!(only_names.unwrap_err().contains("no complete row"));
        assert!(parse("").unwrap_err().contains("no column \"step\""));
        assert!(parse("step,internal\n0,1\n")
            .unwrap_err()
            .contains("no column \"time\""));
    }

    #[test]
    fn a_run_that_begins_again_replaces_its_later_rows() {
        let text = "step,time,internal\n0,0.1,1\n1,0.2,2\n2,0.3,3\n1,0.2,20\n2,0.3,30\n";
        let table = parse(text).unwrap();
        assert_eq!(table.steps, [0, 1, 2]);
        assert_eq!(table.column("internal").unwrap(), [1., 20., 30.]);
        assert!(table.notes[0].contains("again at step 1. 2 earlier rows"));
        assert!(table.doubts.is_empty());
    }

    #[test]
    fn rows_that_cannot_be_read_are_counted() {
        let text = "step,time,internal\n0,0.1,1\n1,0.2\n2,0.3,3,4\nx,0.4,4\n4,nan,5\n5,0.6,nan\n";
        let table = parse(text).unwrap();
        assert_eq!(table.steps, [0, 5]);
        assert!(table.column("internal").unwrap()[1].is_nan());
        assert!(table.doubts[0].contains("4 rows"), "{:?}", table.doubts);
        assert!(table.doubts[0].contains("line 3"));
        assert!(table.doubts[1].ends_with("empty: 1."));
        assert!(table.doubts[2].contains("step 1"), "{:?}", table.doubts);
    }

    #[test]
    fn sets_keep_their_names() {
        let names =
            names_of("step,time,a_Rx,a_Ry,a_Rz,\"b, c_R_Rx\",\"b, c_R_Ry\",\"b, c_R_Rz\",d_Rx");
        assert_eq!(sets_in(&names), ["a", "b, c_R"]);
    }

    #[test]
    fn work_counts_from_the_body_without_a_load() {
        assert_eq!(area_below(&[1., 2.], &[2., 4.], true), [1., 4.]);
        assert_eq!(area_below(&[1., 2.], &[2., 4.], false), [0., 3.]);
        let after = area_below(&[1., f64::NAN, 3.], &[2., 4., 4.], true);
        assert!(after[1].is_nan() && after[2].is_nan());
    }

    #[test]
    fn a_long_table_keeps_its_peaks() {
        let mut text = String::from("step,time,internal\n");
        for step in 0..100_000 {
            let value = if step == 54_321 { 7. } else { 1. };
            text += &format!("{step},{step},{value}\n");
        }
        let table = parse(&text).unwrap();
        let numbers = vec![table.column("internal").unwrap().to_vec()];
        let series = Series::new("a", vec![Column::new("b", None)]);
        let series = table.into_series(series, numbers, &[]);
        assert!(series.rows.len() < MAX_ROWS + 10);
        let has = |step| series.rows.iter().any(|row| row.step == Some(step));
        assert!(has(0) && has(54_321) && has(99_999));
        assert!(series.notes[0].contains("of 100000 rows"));
    }
}
