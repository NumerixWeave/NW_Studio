//! JQ, JIc and KJIc from curves that are in the window.
//!
//! `fracture::resistance` has the rules. Here columns of tables become its input: in millimetres, newtons
//! and megapascals, with a unit for each that the table or the user names.

use serde::Deserialize;

use super::fracture::resistance::{
    j_of_test, resistance, Check, Extension, Kind, Metal, Point, Record, Resistance, Rule,
    Specimen, Stiffness, FROM_NOTHING,
};
use super::job::listed;
use super::series::{Checked, Column, Row, Series, Single, Status};
use super::units::{in_si, names, Kind as Unit};

/// A column of one of the tables.
#[derive(Debug, Clone, Deserialize)]
pub struct Taken {
    pub table: usize,
    pub column: usize,
    /// Goes before that of the column.
    #[serde(default)]
    pub unit: Option<String>,
}

/// What a column says about the size of the crack.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeAs {
    /// The size a, from the line of the load.
    Size,
    /// What it has grown since a0.
    Extension,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum Curve {
    /// J against the extension of the crack.
    Growth { j: Taken, extension: Taken },
    /// Force and displacement of the load, with the crack at each step.
    Test {
        force: Taken,
        displacement: Taken,
        crack: Taken,
        crack_as: SizeAs,
        /// For the force and the displacement of a part of the specimen, as a half model.
        force_times: f64,
        displacement_times: f64,
        stiffness: Stiffness,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    WithBlunting,
    OnlyTearing,
    FromCompliance,
}

/// All lengths in `unit`.
#[derive(Debug, Clone, Deserialize)]
pub struct Sizes {
    pub kind: Kind,
    pub width: f64,
    pub crack: f64,
    pub thickness: f64,
    pub net_thickness: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Strength {
    pub yield_strength: f64,
    pub ultimate_strength: f64,
    /// Of both strengths.
    pub unit: String,
    pub young: f64,
    pub young_unit: String,
    pub poisson: f64,
}

/// The crack front at the start and at the end of the curve.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fronts {
    /// The same crack size over the whole thickness at all times, as in a plane model.
    Uniform,
    /// In the unit of the specimen, at nine places or more.
    At { first: Vec<f64>, last: Vec<f64> },
}

#[derive(Debug, Clone, Deserialize)]
pub struct Question {
    pub tables: Vec<Series>,
    pub curve: Curve,
    pub extension: Holds,
    /// Points of the curve before the maximum force, for sizes from the compliance. In a test the force
    /// tells it.
    #[serde(default)]
    pub before_maximum: Option<usize>,
    pub specimen: Sizes,
    pub metal: Strength,
    pub fronts: Fronts,
}

fn factor(kind: Unit, unit: &str, of: &str) -> Result<f64, String> {
    in_si(kind, unit).ok_or_else(|| {
        format!(
            "Studio does not know the unit {unit:?} of {of}. It knows: {}.",
            names(kind).collect::<Vec<_>>().join(", ")
        )
    })
}

/// A row with a number for each of the columns that were taken.
struct Together {
    step: Option<u64>,
    time: Option<f64>,
    values: Vec<Option<f64>>,
}

impl Question {
    fn column(&self, taken: &Taken) -> Result<(&Series, &Column), String> {
        let gone = "This curve is no longer there.";
        let table = self.tables.get(taken.table).ok_or(gone)?;
        Ok((table, table.columns.get(taken.column).ok_or(gone)?))
    }

    /// Numbers of the column by its unit, in the unit of the SI.
    fn factor(&self, taken: &Taken, kind: Unit) -> Result<f64, String> {
        let (_, column) = self.column(taken)?;
        let unit = taken.unit.as_ref().or(column.unit.as_ref());
        let unit = unit.filter(|unit| !unit.is_empty()).ok_or_else(|| {
            format!(
                "Nobody has named the unit of \"{}\". Choose it.",
                column.name
            )
        })?;
        factor(kind, unit, &format!("\"{}\"", column.name))
    }

    /// The rows of the first column with the numbers of the others: by the step, or line by line within one
    /// table.
    fn together(&self, all: &[&Taken]) -> Result<Vec<Together>, String> {
        for taken in all {
            self.column(taken)?;
        }
        let first = &self.tables[all[0].table];
        let is_one = all.iter().all(|taken| taken.table == all[0].table);
        let has_steps = |taken: &&Taken| {
            self.tables[taken.table]
                .rows
                .iter()
                .any(|row| row.step.is_some())
        };
        if !is_one && !all.iter().all(has_steps) {
            return Err(
                "A table from a file has no steps of this run, so all columns have to come from the same \
                 file."
                    .into(),
            );
        }
        let of_row = |(number, row): (usize, &Row)| {
            let value = |taken: &&Taken| {
                let rows = &self.tables[taken.table].rows;
                let own = match taken.table == all[0].table {
                    true => rows.get(number),
                    false => rows
                        .iter()
                        .find(|own| own.step.is_some() && own.step == row.step),
                };
                own?.values.get(taken.column).copied().flatten()
            };
            Together {
                step: row.step,
                time: row.time,
                values: all.iter().map(value).collect(),
            }
        };
        Ok(first.rows.iter().enumerate().map(of_row).collect())
    }

    fn status(&self, all: &[&Taken]) -> Result<Status, String> {
        // It is an estimate from a simulation in any case.
        let mut worst = Status::Estimate;
        for taken in all {
            let (table, column) = self.column(taken)?;
            worst = worst.max(table.status_of(column));
        }
        Ok(worst)
    }

    fn sources(&self, all: &[&Taken]) -> Vec<(&Series, usize)> {
        let all = all.iter();
        all.map(|taken| (&self.tables[taken.table], taken.column))
            .collect()
    }

    /// All that the user has said.
    fn stated(&self) -> String {
        let Sizes {
            kind,
            width,
            crack,
            thickness,
            net_thickness,
            unit,
        } = &self.specimen;
        let kind = match kind {
            Kind::Bend => "SE(B)",
            Kind::Compact => "C(T)",
            Kind::Disk => "DC(T)",
        };
        let metal = &self.metal;
        let mut all = vec![
            format!(
                "specimen {kind} with W {width}, a0 {crack}, B {thickness} and BN {net_thickness} {unit}"
            ),
            format!(
                "yield strength {} and ultimate strength {} {}",
                metal.yield_strength, metal.ultimate_strength, metal.unit
            ),
            format!("Young's modulus {} {}", metal.young, metal.young_unit),
            format!("Poisson's ratio {}", metal.poisson),
        ];
        if let Curve::Test {
            force_times,
            displacement_times,
            crack_as,
            stiffness,
            ..
        } = &self.curve
        {
            all.push(format!(
                "the force counts {force_times} times and the displacement {displacement_times} times"
            ));
            all.push(match crack_as {
                SizeAs::Size => "the column of the crack has its size".into(),
                SizeAs::Extension => "the column of the crack has its extension since a0".into(),
            });
            all.push(match stiffness {
                Stiffness::Young => "the elastic displacement follows from E".into(),
                Stiffness::PlaneStrain => {
                    "the elastic displacement follows from E / (1 - nu²)".into()
                }
            });
        }
        for taken in self.curve.columns() {
            if let (Some(unit), Ok((_, column))) = (&taken.unit, self.column(taken)) {
                all.push(format!("\"{}\" is in {unit}", column.name));
            }
        }
        if let Fronts::At { first, last } = &self.fronts {
            all.push(format!(
                "crack fronts at the start {first:?} and at the end {last:?} {unit}"
            ));
        }
        format!("From the user: {}.", all.join("; "))
    }
}

impl Curve {
    fn columns(&self) -> Vec<&Taken> {
        match self {
            Self::Growth { j, extension } => vec![j, extension],
            Self::Test {
                force,
                displacement,
                crack,
                ..
            } => vec![force, displacement, crack],
        }
    }
}

/// A curve in mm and N/mm, with the step of each point.
struct Points {
    steps: Vec<(Option<u64>, Option<f64>)>,
    points: Vec<Point>,
    before_maximum: Option<usize>,
    /// Of the test that it comes from.
    checks: Vec<Check>,
}

/// The J of a test, when it is asked for, and JIc with its curve.
pub fn answer(question: &Question) -> Result<Vec<Series>, String> {
    let sizes = &question.specimen;
    let long = 1e3 * factor(Unit::Length, &sizes.unit, "the specimen")?;
    let specimen = Specimen {
        kind: sizes.kind,
        width: long * sizes.width,
        crack: long * sizes.crack,
        thickness: long * sizes.thickness,
        net_thickness: long * sizes.net_thickness,
    };
    let own = &question.metal;
    let strong = 1e-6 * factor(Unit::Stress, &own.unit, "the strengths")?;
    let metal = Metal {
        yield_strength: strong * own.yield_strength,
        ultimate_strength: strong * own.ultimate_strength,
        young: 1e-6 * factor(Unit::Modulus, &own.young_unit, "Young's modulus")? * own.young,
        poisson: own.poisson,
    };
    let columns = question.curve.columns();
    let status = question.status(&columns)?;
    let mut words = Series::new("", Vec::new());
    let mut answers = Vec::new();
    let curve = match &question.curve {
        Curve::Growth { j, extension } => growth(question, j, extension, &mut words)?,
        Curve::Test { .. } => {
            let (points, table) = test(question, &specimen, &metal, &mut words)?;
            let mut table = table;
            table.take_words(&question.sources(&columns));
            table.explain(question.stated());
            (table.columns.iter_mut()).for_each(|column| column.status = Some(status));
            answers.push(table.finish());
            points
        }
    };
    let extension = match question.extension {
        Holds::WithBlunting => Extension::WithBlunting,
        Holds::OnlyTearing => Extension::OnlyTearing,
        Holds::FromCompliance => Extension::FromCompliance {
            before_maximum: (curve.before_maximum.or(question.before_maximum)).ok_or(
                "For sizes from the compliance, say how many points of the curve lie before the maximum \
                 force.",
            )?,
        },
    };
    let fronts = match &question.fronts {
        Fronts::At { first, last } => Some(
            [first, last].map(|front| front.iter().map(|size| long * size).collect::<Vec<f64>>()),
        ),
        Fronts::Uniform => {
            words.explain(
                "You have said that the crack front is uniform. So the rules for the front have nothing to \
                 compare, and are left out.",
            );
            None
        }
    };
    let fronts: Option<[&[f64]; 2]> = fronts.as_ref().map(|[first, last]| [&first[..], &last[..]]);
    let found = resistance(
        &specimen,
        &metal,
        &curve.points,
        extension,
        fronts,
        curve.checks.clone(),
    )?;
    let flow = 0.5 * (metal.yield_strength + metal.ultimate_strength);
    let mut series = drawn(&found, &curve, flow);
    let (table, column) = question.column(columns[0])?;
    series.title = match &question.curve {
        Curve::Growth { .. } => {
            let (other, along) = question.column(columns[1])?;
            format!(
                "JIc from {} of {} against {} of {}",
                column.name, table.title, along.name, other.title
            )
        }
        Curve::Test { .. } => format!("JIc from the force and displacement of {}", table.title),
    };
    series.singles = [
        ("JQ", "kJ/m²", found.j_q),
        ("JIc", "kJ/m²", found.j_ic),
        ("KJIc", "MPa√m", found.k_j_ic),
    ]
    .map(|(name, unit, value)| Single {
        name: name.into(),
        unit: unit.into(),
        value,
    })
    .into();
    let (_, crack) = question.column(columns[columns.len() - 1])?;
    let is_followed = GROWTH.iter().any(|start| crack.name.starts_with(start));
    let text = |check: &Check| match is_followed && check.text.starts_with(FROM_NOTHING) {
        true => format!(
            "{} This says nothing here, because a followed crack always starts with zero.",
            check.text
        ),
        false => check.text.clone(),
    };
    let checked = found.checks.iter().map(|check| Checked {
        rule: match check.rule {
            Rule::Data => "rule of the data, without which there is no JQ",
            Rule::Size => "rule of the size, without which JQ is not JIc",
            Rule::Own => "Studio's own rule, without which there is no JQ",
        }
        .into(),
        holds: check.holds,
        text: text(check),
    });
    series.checks = checked.collect();
    let failed = series.checks.iter().filter(|check| !check.holds).count();
    if failed > 0 {
        series.explain(match found.j_q {
            None => format!("There is no JQ and no JIc: {failed} of the checks below fail."),
            Some(_) => {
                format!("JQ is not JIc, because it depends on the size of the specimen: {failed} of the checks below fail.")
            }
        });
    }
    words
        .reasons
        .into_iter()
        .for_each(|text| series.explain(text));
    for text in &found.notes {
        // How the extension is taken decides on the number, so it stands beside it.
        let is_reason = [
            "This is an estimate",
            "The extension is taken",
            "The crack sizes are taken",
        ];
        match is_reason.iter().any(|start| text.starts_with(start)) {
            true => series.explain(text.clone()),
            false => series.note(text.clone()),
        }
    }
    series.explain(question.stated());
    series.take_words(&question.sources(&columns));
    (series.columns.iter_mut()).for_each(|column| column.status = Some(status));
    answers.push(series.finish());
    Ok(answers)
}

/// Starts of the names of columns that say how far a followed crack has grown since Studio found it.
const GROWTH: [&str; 2] = ["extension along", "mean extension over"];

/// Starts of the names of columns of a followed crack that are places or whole sizes.
const SIZES: [&str; 5] = [
    "length",
    "longest crack",
    "mean length over",
    "tip ",
    "thickness",
];

/// A column of a followed crack does not say all that the user has to know, and some of them are no extension at
/// all. Their names tell them, because these stay in a saved table and in one curve against another.
fn doubt_crack(
    question: &Question,
    taken: &Taken,
    crack_as: SizeAs,
    words: &mut Series,
) -> Result<(), String> {
    let name = &question.column(taken)?.1.name;
    let is_one_of = |starts: &[&str]| starts.iter().any(|start| name.starts_with(start));
    let elsewhere = "If the numbers are from elsewhere, give the column another name in its file.";
    if name.starts_with("extension to any side") {
        return Err(
            "The extension to any side also counts growth along the front and in thickness, so it is not \
             for a resistance curve. Follow the crack with the width of its front, or with the direction \
             in which it grows."
                .into(),
        );
    }
    if crack_as == SizeAs::Extension && is_one_of(&SIZES) {
        return Err(format!(
            "\"{name}\" is a place or a whole size of a followed crack, and not what it has grown. Take \
             \"mean extension over a front\" or \"extension along\" of the same table. {elsewhere}"
        ));
    }
    let is_extension = is_one_of(&GROWTH);
    if (is_extension || is_one_of(&SIZES)) && question.extension != Holds::OnlyTearing {
        return Err(format!(
            "Studio measures \"{name}\" from whole elements that are damaged or eroded. That is a torn length \
             without the blunting of the tip, so say that the extension holds only tearing. {elsewhere}"
        ));
    }
    if name.starts_with("extension along") {
        words.explain(
            "The extension is that of the farthest place of the front. The standard wants the mean over the \
             thickness, which is less when the crack runs ahead in the middle.",
        );
    }
    if is_extension {
        words.explain(
            "The extension of a followed crack counts from the first step in which it was long enough. Growth \
             before that step is missing: by so much the curve lies too far to the left, and JQ is too high.",
        );
    }
    Ok(())
}

fn growth(
    question: &Question,
    j: &Taken,
    extension: &Taken,
    words: &mut Series,
) -> Result<Points, String> {
    let factors = [
        1e-3 * question.factor(j, Unit::Release)?,
        1e3 * question.factor(extension, Unit::Length)?,
    ];
    doubt_crack(question, extension, SizeAs::Extension, words)?;
    let rows = question.together(&[j, extension])?;
    let mut found = Points {
        steps: Vec::new(),
        points: Vec::new(),
        before_maximum: None,
        checks: Vec::new(),
    };
    for row in &rows {
        if let [Some(j), Some(extension)] = row.values[..] {
            found.steps.push((row.step, row.time));
            found.points.push(Point {
                extension: factors[1] * extension,
                j: factors[0] * j,
            });
        }
    }
    if found.points.is_empty() {
        return Err("These two curves have no step with both numbers.".into());
    }
    let left_out = rows.len() - found.points.len();
    if left_out > 0 {
        words.explain(format!(
            "{left_out} of {} steps have only one of the two numbers and are left out.",
            rows.len()
        ));
    }
    Ok(found)
}

/// J of a test, as points and as a table over the steps.
fn test(
    question: &Question,
    specimen: &Specimen,
    metal: &Metal,
    words: &mut Series,
) -> Result<(Points, Series), String> {
    let Curve::Test {
        force,
        displacement,
        crack,
        crack_as,
        force_times,
        displacement_times,
        stiffness,
    } = &question.curve
    else {
        return Err("There is no force.".into());
    };
    let is_factor = |x: &f64| *x > 0. && x.is_finite();
    if !is_factor(force_times) || !is_factor(displacement_times) {
        return Err("The force and the displacement count a number of times above zero.".into());
    }
    let factors = [
        force_times * question.factor(force, Unit::Force)?,
        displacement_times * 1e3 * question.factor(displacement, Unit::Displacement)?,
        1e3 * question.factor(crack, Unit::Length)?,
    ];
    let rows = question.together(&[force, displacement, crack])?;
    let is_extension = *crack_as == SizeAs::Extension;
    doubt_crack(question, crack, *crack_as, words)?;
    let (mut records, mut steps, mut before) = (Vec::new(), Vec::new(), Vec::new());
    let mut has_crack = false;
    for row in &rows {
        let [Some(force), Some(displacement), size] = row.values[..] else {
            continue;
        };
        let size = match size {
            Some(size) if is_extension => specimen.crack + factors[2] * size,
            Some(size) => factors[2] * size,
            // Until a crack is found, nothing has grown.
            None if is_extension && !has_crack => {
                before.push(row.step);
                specimen.crack
            }
            None => continue,
        };
        has_crack |= row.values[2].is_some();
        steps.push((row.step, row.time));
        records.push(Record {
            force: factors[0] * force,
            displacement: factors[1] * displacement,
            crack: size,
        });
    }
    if !has_crack || records.len() < 2 {
        return Err(
            "Fewer than two steps have a force, a displacement and a crack, so there is no J of a test."
                .into(),
        );
    }
    if !before.is_empty() {
        let numbers: Vec<u64> = before.iter().flatten().copied().collect();
        words.explain(format!(
            "The crack has no extension yet in {}, before the first one that was measured. It is taken as a0 \
             there.",
            match numbers.is_empty() {
                true => format!("{} rows", before.len()),
                false => listed(&numbers),
            }
        ));
    }
    let left_out = rows.len() - records.len();
    if left_out > 0 {
        words.explain(format!(
            "{left_out} of {} steps lack one of the numbers and are left out. The work between their \
             neighbours follows a straight line.",
            rows.len()
        ));
    }
    let largest = (0..records.len()).max_by(|a, b| {
        let size = |at: &usize| records[*at].force.abs();
        // Of several alike, the first.
        size(a).total_cmp(&size(b)).then(b.cmp(a))
    });
    let largest = largest.unwrap_or(0);
    let most = &records[largest];
    if most.force * (most.displacement - records[0].displacement) < 0. {
        return Err(
            "Force and displacement have opposite signs at the maximum force. Take the force that acts on \
             the specimen in the direction of the displacement."
                .into(),
        );
    }
    if (records[0].force / most.force).abs() > 0.5 {
        words.explain(
            "The first step already has more than half of the maximum force. J takes it as the start, where the \
             specimen is still elastic, so plastic work before it is missing.",
        );
    }
    let found = j_of_test(specimen, metal, *stiffness, &records)?;
    found
        .notes
        .iter()
        .for_each(|text| words.explain(text.clone()));
    let columns = vec![
        Column::new("J of the test", Some("kJ/m²".into())).drawn(true),
        Column::new("extension of the crack", Some("mm".into())),
        Column::new("size of the crack", Some("mm".into())),
    ];
    let (source, _) = question.column(force)?;
    let mut table = Series::new(format!("J of the test with {}", source.title), columns);
    table.time_name.clone_from(&source.time_name);
    let mut points = Vec::new();
    for ((step, time), (record, j)) in steps.iter().zip(records.iter().zip(&found.j)) {
        let extension = record.crack - specimen.crack;
        points.push(Point { extension, j: *j });
        table.rows.push(Row {
            step: *step,
            time: *time,
            values: [*j, extension, record.crack].map(Some).into(),
        });
    }
    if table.rows.iter().all(|row| row.time.is_none()) {
        table.across = Some(1);
    }
    words
        .reasons
        .iter()
        .for_each(|text| table.explain(text.clone()));
    let points = Points {
        steps,
        points,
        before_maximum: Some(largest),
        checks: vec![found.check],
    };
    Ok((points, table))
}

/// Rows of the fit, enough for a smooth line.
const PIECES: usize = 40;

/// The points and all lines of the construction. A line has rows of its own, in which the other columns are
/// empty.
fn drawn(found: &Resistance, curve: &Points, flow: f64) -> Series {
    let j = || Some("kJ/m²".to_string());
    let line = |name: &str| Column::new(name, j()).drawn(true);
    let columns = vec![
        Column::new("extension with blunting", Some("mm".into())),
        line("J, points of the fit").dots(),
        line("J, points left out").dots(),
        line("power law"),
        line("construction line"),
        line("exclusion lines at 0.15 mm and 1.5 mm"),
        line("line at 0.2 mm"),
    ];
    let count = columns.len();
    let mut series = Series::new("", columns);
    series.across = Some(0);
    let mut row = |at: usize, (step, time): (Option<u64>, Option<f64>), x: f64, j: Option<f64>| {
        let mut values = vec![None; count];
        values[0] = Some(x);
        values[at] = j;
        series.rows.push(Row { step, time, values });
    };
    let nowhere = (None, None);
    let points = found.points.iter().zip(&found.is_used).zip(&curve.steps);
    for ((point, is_used), step) in points {
        let at = if *is_used { 1 } else { 2 };
        row(at, *step, point.extension, Some(point.j));
    }
    if let (Some([factor, exponent]), Some([low, high])) = (found.power_law, found.limits) {
        for piece in 0..=PIECES {
            let x = low + (high - low) * piece as f64 / PIECES as f64;
            row(3, nowhere, x, Some(factor * x.powf(exponent)));
        }
    }
    let of_points = found.points.iter().map(|point| point.j);
    let of_law = found.crossing.map(|point| point.j);
    let top = 1.1 * of_points.chain(of_law).fold(0., f64::max);
    for (at, offsets) in [(4, &[0.][..]), (5, &[0.15, 1.5]), (6, &[0.2])] {
        for offset in offsets {
            row(at, nowhere, *offset, Some(0.));
            row(at, nowhere, offset + top / (2. * flow), Some(top));
            // A gap, so that two lines are not joined.
            row(at, nowhere, *offset, None);
        }
    }
    series
}
