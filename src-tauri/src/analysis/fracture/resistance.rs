//! JIc from a resistance curve: J against the extension of the crack.
//!
//! It follows ASTM E1820-21. Later editions were not compared.
//!
//! | rule | section |
//! |---|---|
//! | flow stress, the mean of yield and ultimate strength | 3.2.9 |
//! | crack from 0.45 to 0.70 of the width; side grooves of at most a quarter of the thickness | 7.4.2, 7.5 |
//! | mean size of a front, where the two ends count half | 8.5.3 |
//! | each front straight within `0.1 sqrt(b0 BN)` | 9.1.4 |
//! | growth at each place at least half of the mean growth | 9.1.5.1 |
//! | the end of the curve agrees with the growth between the fronts | 9.1.5.2 |
//! | K | A1.4.1, A2.4.1, A3.5.1, and the same in E399-23 |
//! | J step by step, its factors, and the compliance | A1.4.2.2, A2.4.2.2, A3.5.2.2 |
//! | range of cracks for K and the compliance | tables A12.1 and A12.2 |
//! | original crack size from sizes that the compliance gave, and the rules for it | A9.3.3, A9.4, A9.9.2, X1 |
//! | slope 2 of the construction line, exclusion lines, offset, largest J | A9.6.1 to A9.6.3 |
//! | a point on each side of the line at 0.5 mm | A9.6.4 |
//! | points of the first fit, and those that are left for the second one | A9.6.5, A9.6.6.5 |
//! | at least 5 points | A9.6.6.6 |
//! | exponent below 1 | A9.9.1 |
//! | thickness and ligament above `10 JQ / flow stress` | A9.10 |
//! | `KJIc = sqrt(E' JIc)` | A9.11 |
//!
//! For the cubic term of the compliance of SE(B), A1.4.2.2 has -4.443 and table A12.2 has -4.433. The first one
//! is used; the difference is below 1 %.
//!
//! What public papers say about other editions:
//!
//! - E1820-18a1 also asked for a slope of the law at JQ below the flow stress (E. Lucon et al.,
//!   NIST TN 2065, 2019).
//! - E1820-20b has the same lines and the same fit (E. Lucon, NIST IR 8421, 2022).
//! - E1820-23a has the same lines, largest J and steps for J. Older editions had `b0 * flow stress / 15` as the
//!   largest J (E. Lucon, Theor. Appl. Fract. Mech. 128, 2023, 104139).
//!
//! Studio's own rules, which can refuse JIc: the law must rise, the points must lie close to it, the curve must
//! start where the crack has not grown, the first slope of a test must be that of the specimen, and the first
//! crack front must have its crack size. Their checks say so. Studio's own, too, is that the
//! blunting is added to a torn length, and the notes on the steps and the stiffness of a test.
//!
//! Not covered: specimens that break before the curve passes the line at 0.5 mm or 0.2 mm (A9.7, A9.8), and the
//! rules on equipment, fatigue cracking, alignment, rate and temperature.

use serde::Deserialize;

/// Of the line that a blunting tip follows, in flow stresses.
const SLOPE: f64 = 2.;
const OFFSET: f64 = 0.2;
const EXCLUDED: [f64; 2] = [0.15, 1.5];
const BETWEEN_ZONES: f64 = 0.5;
const FEWEST_POINTS: usize = 5;
/// For the fit of the original crack size: all points, and those from 0.4 JQ to JQ.
const FEWEST_BEFORE: [usize; 2] = [8, 3];
const LEAST_CORRELATION: f64 = 0.96;
/// Of the crack before it grows, as a part of the width.
const CRACKS: [f64; 2] = [0.45, 0.7];
/// Of the net thickness, as a part of the thickness.
const LEAST_NET: f64 = 0.75;
/// For sizes that are exactly at a limit.
const ROUNDING: f64 = 1e-9;
/// Root mean square distance of the points from the power law, as a part of J. The points of a test with
/// scatter of some percent pass.
const MOST_SCATTER: f64 = 0.1;
/// Between two values of the original crack size: a part of the width, or millimetres if that is more.
const MOST_SIZE_ERROR: [f64; 2] = [0.01, 0.5];
/// Growth of the crack in one step of a test, as a part of the ligament, before a note is given.
const LARGE_STEP: f64 = 0.01;
/// Between the first slope of a test and the calculated one, before a note is given. The wrong modulus gives
/// 9 % for steel, the formulas are good to 1 %.
const MOST_STIFFNESS_ERROR: f64 = 0.05;
/// The same, before JIc is refused. A force or displacement of half the specimen gives a factor of two.
const WRONG_STIFFNESS: f64 = 0.2;
/// Start of the text of the check that the first point has no growth yet.
pub const FROM_NOTHING: &str = "A curve that starts where the crack has not grown";
/// Between the first point of a curve and the line of the blunting, in mm. An error of this size in the crack
/// at the start changes JIc by about 4 % for `J = 200 sqrt(extension)`.
const MOST_START: f64 = 0.02;

/// Goes with a curve that is too short.
const BROKEN: &str =
    " The standard has another way for a specimen that breaks before; Studio does not have \
                      it, and a run that ends early is no such case.";

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Bend specimen SE(B) on supports that are four times its width apart.
    Bend,
    /// Compact specimen C(T).
    Compact,
    /// Disk-shaped compact specimen DC(T).
    Disk,
}

/// Lengths in mm.
#[derive(Debug, Clone, Copy)]
pub struct Specimen {
    pub kind: Kind,
    /// W.
    pub width: f64,
    /// a0, before the crack grows.
    pub crack: f64,
    /// B.
    pub thickness: f64,
    /// BN, between the side grooves. The thickness where there are none.
    pub net_thickness: f64,
}

/// Stresses in MPa.
#[derive(Debug, Clone, Copy)]
pub struct Metal {
    pub yield_strength: f64,
    pub ultimate_strength: f64,
    pub young: f64,
    pub poisson: f64,
}

/// What the elastic part of the displacement follows from.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stiffness {
    /// E, as the standard has it, for tests and models in three dimensions.
    Young,
    /// `E / (1 - nu^2)`, for a model in plane strain, which is stiffer.
    PlaneStrain,
}

/// A step of a test, in N and mm: force, displacement of the point of the load along it, and size of the crack at this step.
/// The opening of the crack mouth is another displacement and gives a wrong J.
#[derive(Debug, Clone, Copy)]
pub struct Record {
    pub force: f64,
    pub displacement: f64,
    pub crack: f64,
}

#[derive(Debug, Clone)]
pub struct TestJ {
    /// For each record, in N/mm.
    pub j: Vec<f64>,
    /// For [`resistance`]: whether the first slope is that of the specimen.
    pub check: Check,
    /// Signs that the records do not suit the formulas.
    pub notes: Vec<String>,
}

/// A step of a resistance curve, in mm and N/mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub extension: f64,
    pub j: f64,
}

/// Where the extension of the points comes from, and what it contains. The construction line stands for the
/// blunting of the tip, by which a crack seems to grow before it tears: `J / (2 flow stress)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Extension {
    /// Tearing and blunting, as in a test, or where the moved tip of a blunted crack is followed.
    WithBlunting,
    /// Only the torn length: erased elements, a phase field, opened cohesive elements. The blunting is
    /// added.
    OnlyTearing,
    /// Crack sizes that were estimated from the elastic compliance at unloadings, less the crack size of the
    /// specimen. They contain the blunting. The original crack size is fitted again, and the standard has
    /// more rules for such a curve.
    FromCompliance {
        /// How many points of the curve lie before the maximum force.
        before_maximum: usize,
    },
}

/// What it means when a check fails.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rule {
    /// The standard gives no toughness at all, not even JQ.
    Data,
    /// JQ depends on the size of the specimen and is not JIc.
    Size,
    /// Not from the standard. Studio gives no JQ, as for `Data`.
    Own,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub rule: Rule,
    pub holds: bool,
    /// What is asked for, and what there is.
    pub text: String,
}

/// Lengths in mm, J in N/mm, which is kJ/m².
#[derive(Debug, Clone)]
pub struct Resistance {
    /// With the blunting in the extension, from the fitted original crack size if there is one.
    pub points: Vec<Point>,
    /// Whether the fit uses each point.
    pub is_used: Vec<bool>,
    /// `J = C1 (extension / 1 mm) ^ C2`.
    pub power_law: Option<[f64; 2]>,
    /// The crossing of the power law with the line at 0.2 mm. It is JQ only when `j_q` is there.
    pub crossing: Option<Point>,
    /// The slope of the power law there, in MPa.
    pub slope: Option<f64>,
    /// J at the crossing, when all checks hold but perhaps those of the size.
    pub j_q: Option<f64>,
    /// JQ, when all checks hold.
    pub j_ic: Option<f64>,
    /// `sqrt(E' JIc)` in MPa sqrt(m).
    pub k_j_ic: Option<f64>,
    pub checks: Vec<Check>,
    pub largest_j: f64,
    /// The extensions where the first power law meets the exclusion lines. Points outside are left out of the
    /// second one, which is `power_law`.
    pub limits: Option<[f64; 2]>,
    pub notes: Vec<String>,
}

impl Specimen {
    fn check(&self) -> Result<(), String> {
        let sizes = [self.width, self.crack, self.thickness, self.net_thickness];
        let is_size = sizes.iter().all(|size| *size > 0. && size.is_finite());
        if !is_size || self.crack >= self.width || self.net_thickness > self.thickness {
            return Err(
                "The specimen needs sizes above zero, a crack shorter than its width, and a net \
                 thickness that is not above the thickness."
                    .into(),
            );
        }
        Ok(())
    }

    /// `K B sqrt(W) / P`, without side grooves, for `x = a / W`.
    fn k_shape(&self, x: f64) -> f64 {
        let deep = (1. - x).powf(1.5);
        match self.kind {
            Kind::Bend => {
                let sum = 1.99 - x * (1. - x) * (2.15 - 3.93 * x + 2.7 * x * x);
                4. * 3. * x.sqrt() * sum / (2. * (1. + 2. * x) * deep)
            }
            Kind::Compact => (2. + x) * polynomial(&[0.886, 4.64, -13.32, 14.72, -5.6], x) / deep,
            Kind::Disk => (2. + x) * polynomial(&[0.76, 4.8, -11.58, 11.43, -4.08], x) / deep,
        }
    }

    /// Elastic displacement of the load for each force, times the modulus and the effective thickness.
    fn compliance_shape(&self, x: f64) -> f64 {
        let compact = (1. + x) / (1. - x);
        match self.kind {
            Kind::Bend => {
                (4. / (1. - x)).powi(2) * polynomial(&[1.193, -1.98, 4.478, -4.443, 1.739], x)
            }
            Kind::Compact => {
                let terms = [2.163, 12.219, -20.065, -0.9925, 20.609, -9.9314];
                compact * compact * polynomial(&terms, x)
            }
            Kind::Disk => compact * compact * polynomial(&[2.0462, 9.6496, -13.7346, 6.1748], x),
        }
    }

    /// The cracks for which K and the compliance are known, as a part of the width.
    fn range(&self) -> [f64; 2] {
        match self.kind {
            Kind::Bend => [0., 1.],
            Kind::Compact => [0.2, 0.975],
            Kind::Disk => [0.2, 0.8],
        }
    }

    /// The factors of the plastic work and of the growth, for a ligament as a part of the width.
    fn plastic_factors(&self, ligament: f64) -> [f64; 2] {
        match self.kind {
            Kind::Bend => [1.9, 0.9],
            Kind::Compact | Kind::Disk => [2. + 0.522 * ligament, 1. + 0.76 * ligament],
        }
    }
}

fn polynomial(factors: &[f64], x: f64) -> f64 {
    factors
        .iter()
        .rev()
        .fold(0., |sum, factor| sum * x + factor)
}

/// J at each step of a test with one specimen, by the method for resistance curves. The first record is taken as
/// the start, where force and displacement are still elastic.
///
/// Each record needs its own crack size, and J is then corrected for the growth. Where only the growth at the end
/// is known, the plastic part comes out some percent too high. The compliance is calculated from the crack
/// size, also when the sizes were estimated from a measured one.
pub fn j_of_test(
    specimen: &Specimen,
    metal: &Metal,
    stiffness: Stiffness,
    records: &[Record],
) -> Result<TestJ, String> {
    specimen.check()?;
    metal.check()?;
    let Specimen {
        width,
        thickness,
        net_thickness,
        ..
    } = *specimen;
    let is_wrong = |record: &&Record| {
        let numbers = [record.force, record.displacement, record.crack];
        !(numbers.iter().all(|x| x.is_finite()) && record.crack > 0. && record.crack < width)
    };
    if records.iter().any(|record| is_wrong(&record)) {
        return Err("Each step needs a force, a displacement and a crack within the width.".into());
    }
    let [low, high] = specimen.range();
    let is_out = |record: &Record| !(low..=high).contains(&(record.crack / width));
    if let Some(at) = records.iter().position(is_out) {
        return Err(format!(
            "The formulas of this specimen are for cracks from {low} to {high} of its width. Step {} has {:.3}.",
            at + 1,
            records[at].crack / width
        ));
    }
    let plane = metal.young / (1. - metal.poisson * metal.poisson);
    let modulus = match stiffness {
        Stiffness::Young => metal.young,
        Stiffness::PlaneStrain => plane,
    };
    let effective = thickness - (thickness - net_thickness).powi(2) / thickness;
    let elastic = |record: &Record| {
        record.force * specimen.compliance_shape(record.crack / width) / (modulus * effective)
    };
    let bent = |record: &Record| record.displacement - elastic(record);
    let mut plastic = 0.;
    let mut before = records.first();
    let each = records.iter().map(|record| {
        let last = before.replace(record).unwrap_or(record);
        let work = 0.5 * (record.force + last.force) * (bent(record) - bent(last));
        let ligament = width - last.crack;
        let [by_work, by_growth] = specimen.plastic_factors(ligament / width);
        let growth = (record.crack - last.crack) / ligament;
        plastic = (plastic + by_work / ligament * work / net_thickness) * (1. - by_growth * growth);
        let area = (thickness * net_thickness * width).sqrt();
        let k = record.force / area * specimen.k_shape(record.crack / width);
        k * k / plane + plastic
    });
    let j = each.collect();

    let mut notes = Vec::new();
    let loaded = records
        .first()
        .and_then(|first| Some((first, records.iter().find(|r| r.force != first.force)?)));
    let slope = loaded.map_or(f64::NAN, |(first, next)| {
        1. + (bent(next) - bent(first)) / (elastic(next) - elastic(first))
    });
    if (slope - 1.).abs() > MOST_STIFFNESS_ERROR {
        notes.push(format!(
            "At the start of the test the displacement for each force is {slope:.2} times the calculated elastic \
             one. The force may be that of a part of the specimen, or counted a wrong number of times: then \
             all of J is wrong. Or the displacement is not that of the load, the first step is plastic \
             already, or the modulus does not suit the model: E, or E / (1 - nu^2) in plane strain. Then the \
             plastic part of J is wrong."
        ));
    }
    let holds = (slope - 1.).abs() <= WRONG_STIFFNESS;
    let mut text = format!(
        "A displacement for each force at the start of the test within {:.0} % of the calculated elastic one: \
         {slope:.2} times as much.",
        100. * WRONG_STIFFNESS
    );
    if !holds {
        text += " Look first at the force and at how many times it counts, then at the displacement, the size \
                 of the first step and the modulus.";
    }
    let check = Check {
        rule: Rule::Own,
        holds,
        text,
    };
    let steps = records.windows(2);
    let largest = steps
        .map(|step| (step[1].crack - step[0].crack) / (width - step[0].crack))
        .fold(0., f64::max);
    if largest > LARGE_STEP {
        notes.push(format!(
            "The crack grows by up to {:.1} % of the ligament in one step. J needs small and even steps. \
             Above {:.0} %, which is Studio's own limit, more steps of output are better.",
            100. * largest,
            100. * LARGE_STEP
        ));
    }
    Ok(TestJ { j, check, notes })
}

impl Metal {
    fn check(&self) -> Result<(), String> {
        let is_right = self.yield_strength > 0.
            && self.ultimate_strength >= self.yield_strength
            && self.ultimate_strength.is_finite()
            && self.young > 0.
            && self.young.is_finite()
            && (0. ..0.5).contains(&self.poisson);
        is_right.then_some(()).ok_or_else(|| {
            "The material needs a yield strength, an ultimate strength that is not lower, E above \
             zero, and Poisson's ratio from 0 to below 0.5."
                .into()
        })
    }
}

/// A line through the points where nothing but blunting has moved the tip, shifted by an offset.
fn on_line(flow: f64, offset: f64, extension: f64) -> f64 {
    SLOPE * flow * (extension - offset)
}

/// The least squares line through the logarithms.
fn power_law(points: &[Point]) -> Option<[f64; 2]> {
    let logs = points.iter().map(|p| (p.extension.ln(), p.j.ln()));
    let count = points.len() as f64;
    let (x, y) = logs.clone().fold((0., 0.), |sum, (x, y)| {
        (sum.0 + x / count, sum.1 + y / count)
    });
    let across: f64 = logs.clone().map(|p| (p.0 - x) * (p.0 - x)).sum();
    let both: f64 = logs.map(|p| (p.0 - x) * (p.1 - y)).sum();
    (points.len() > 1 && across > 1e-12).then(|| [(y - both / across * x).exp(), both / across])
}

/// The original crack size from estimates `a = a0 + J / (2 flow stress) + B J^2 + C J^3`, as the difference from the
/// size that the extensions start from, and the correlation of the estimates with the fit.
fn original_size(points: &[Point], flow: f64) -> Option<(f64, f64)> {
    // J is scaled to 1 for the sake of the rounding.
    let largest = points.iter().map(|p| p.j.abs()).fold(0., f64::max);
    let terms = |p: &Point| [1., (p.j / largest).powi(2), (p.j / largest).powi(3)];
    let blunting = |p: &Point| p.j / (SLOPE * flow);
    let mut rows = [[0.; 4]; 3];
    for p in points {
        let terms = terms(p);
        for (row, term) in rows.iter_mut().zip(terms) {
            for (sum, other) in row.iter_mut().zip(terms) {
                *sum += term * other;
            }
            row[3] += term * (p.extension - blunting(p));
        }
    }
    // The matrix is symmetric and positive, so no rows need to change places.
    for at in 0..3 {
        let pivot = rows[at];
        if pivot[at].is_nan() || pivot[at] <= 1e-12 * points.len() as f64 {
            return None;
        }
        for row in (0..3).filter(|row| *row != at) {
            let part = rows[row][at] / pivot[at];
            for (value, other) in rows[row].iter_mut().zip(pivot) {
                *value -= part * other;
            }
        }
    }
    let factors = [0, 1, 2].map(|at| rows[at][3] / rows[at][at]);
    let fitted = |p: &Point| {
        let terms = terms(p);
        blunting(p) + (0..3).map(|at| factors[at] * terms[at]).sum::<f64>()
    };
    let count = points.len() as f64;
    let mean = |of: &dyn Fn(&Point) -> f64| points.iter().map(of).sum::<f64>() / count;
    let (x, y) = (mean(&fitted), mean(&|p| p.extension));
    let both = mean(&|p| (fitted(p) - x) * (p.extension - y));
    let across = mean(&|p| (fitted(p) - x).powi(2)) * mean(&|p| (p.extension - y).powi(2));
    Some((factors[0], both / across.sqrt()))
}

/// Where the power law meets a shifted line.
fn crossing([factor, exponent]: [f64; 2], flow: f64, offset: f64) -> Option<Point> {
    let is_above = |x: f64| on_line(flow, offset, x) > factor * x.powf(exponent);
    let mut high = 2. * offset;
    while !is_above(high) {
        high *= 2.;
        // A law that is steeper than the line never meets it.
        if high > 1e6 {
            return None;
        }
    }
    let mut low = offset;
    for _ in 0..100 {
        let middle = 0.5 * (low + high);
        if is_above(middle) {
            high = middle;
        } else {
            low = middle;
        }
    }
    Some(Point {
        extension: high,
        j: on_line(flow, offset, high),
    })
}

/// The mean size of a crack front, where the two ends count half, and the largest distance from it.
fn mean_size(front: &[f64]) -> (f64, f64) {
    let ends = front[0] + front[front.len() - 1];
    let mean = (front.iter().sum::<f64>() - 0.5 * ends) / (front.len() - 1) as f64;
    let off = front.iter().map(|size| (size - mean).abs());
    (mean, off.fold(0., f64::max))
}

/// JQ from a resistance curve, and JIc when all that the standard asks for holds.
///
/// The points of the curve are in the order of the test. The curve ends where the last front is taken. `checks`
/// are those of the curve itself, as that of [`j_of_test`].
///
/// `fronts` has the crack sizes, not the extensions, before the crack grows and at the end, both at the same places:
/// nine or more, evenly spaced, from 0.005 W inside one surface or root of a side groove to 0.005 W inside
/// the other. The standard has nine; all that are given are checked. The growth between the fronts must contain
/// the blunting if the extension of the curve does. `None` stands for a front that is the same over the
/// thickness at all times, as in a model of a plane. The rules for the fronts have nothing to compare then.
pub fn resistance(
    specimen: &Specimen,
    metal: &Metal,
    curve: &[Point],
    extension: Extension,
    fronts: Option<[&[f64]; 2]>,
    mut checks: Vec<Check>,
) -> Result<Resistance, String> {
    specimen.check()?;
    metal.check()?;
    if curve
        .iter()
        .any(|p| !(p.j.is_finite() && p.extension.is_finite()))
    {
        return Err("The resistance curve has a value that is not a number.".into());
    }
    let sizes = fronts.iter().flatten();
    if sizes.clone().any(|front| front.len() < 9) {
        return Err("A crack front needs its size at nine or more places.".into());
    }
    if fronts.is_some_and(|[first, last]| first.len() != last.len()) {
        return Err("Both crack fronts need their sizes at the same places.".into());
    }
    if matches!(extension, Extension::FromCompliance { before_maximum } if before_maximum > curve.len())
    {
        return Err(
            "The curve has fewer points than are said to lie before the maximum force.".into(),
        );
    }
    if let Some(size) = sizes
        .flat_map(|front| front.iter())
        .find(|size| !(**size > 0. && **size < specimen.width))
    {
        return Err(format!(
            "A crack front has the size {size}, which is not within the width of the specimen."
        ));
    }
    let grown = curve.iter().map(|p| specimen.crack + p.extension);
    if let Some(size) = grown.clone().find(|size| *size >= specimen.width) {
        return Err(format!(
            "The crack grows to {size} mm, which is not within the width of the specimen."
        ));
    }
    let flow = 0.5 * (metal.yield_strength + metal.ultimate_strength);
    let mut points: Vec<Point> = curve
        .iter()
        .map(|p| match extension {
            Extension::WithBlunting | Extension::FromCompliance { .. } => *p,
            Extension::OnlyTearing => Point {
                extension: p.extension + p.j.max(0.) / (SLOPE * flow),
                ..*p
            },
        })
        .collect();
    let mut check =
        |rule: Rule, holds: bool, text: String| checks.push(Check { rule, holds, text });
    let within = (MOST_SIZE_ERROR[0] * specimen.width).max(MOST_SIZE_ERROR[1]);
    let means = fronts.map(|fronts| fronts.map(mean_size));
    let known = specimen.crack;
    let mut end = curve.last().map(|p| p.extension);
    if let Extension::FromCompliance { before_maximum } = extension {
        let fit = original_size(&points[..before_maximum], flow);
        let (shift, correlation) = fit.unwrap_or((0., 0.));
        for p in &mut points {
            p.extension -= shift;
        }
        end = end.map(|end| end - shift);
        check(
            Rule::Data,
            before_maximum >= FEWEST_BEFORE[0],
            format!(
                "At least {} points before the maximum force, for the original crack size: {before_maximum}.",
                FEWEST_BEFORE[0]
            ),
        );
        check(
            Rule::Data,
            correlation > LEAST_CORRELATION,
            format!(
                "A correlation above {LEAST_CORRELATION} in the fit of the original crack size: {correlation:.3}."
            ),
        );
        let original = means.map_or(known, |[first, _]| first.0);
        let fitted = known + shift;
        check(
            Rule::Data,
            fit.is_some() && (fitted - original).abs() <= within,
            format!(
                "The fitted original crack size within {within:.2} mm of the measured one, {original:.2} mm: \
                 {fitted:.2} mm."
            ),
        );
    } else if let Some(first) = points.first() {
        let off = first.extension - first.j.max(0.) / (SLOPE * flow);
        let holds = off.abs() <= MOST_START;
        let mut text = format!(
            "{FROM_NOTHING}, but for its blunting of J / (2 flow stress), \
             within {MOST_START} mm: {off:.3} mm."
        );
        if !holds {
            text += " The crack at the start may have another size than a0, or the first steps are missing. All \
                     extensions are then wrong by about as much, or cannot be compared with zero.";
        }
        check(Rule::Own, holds, text);
    }
    let thickness = specimen.thickness;
    let ligament = specimen.width - specimen.crack;
    let largest_j = ligament * flow / 7.5;

    let is_beyond = |p: &Point, offset: f64| p.j <= on_line(flow, offset, p.extension);
    let is_between = |p: &Point, [from, to]: [f64; 2]| is_beyond(p, from) && !is_beyond(p, to);
    let is_inside = |p: &Point| p.j > 0. && p.j <= largest_j && is_between(p, EXCLUDED);
    let chosen = |is_used: &[bool]| -> Vec<Point> {
        let used = points.iter().zip(is_used).filter(|(_, used)| **used);
        used.map(|(point, _)| *point).collect()
    };
    // Back from the last point inside to the first one that is left of the lines. An early point with a low
    // J and too large an extension does not count then.
    let last = points.iter().rposition(is_inside).map_or(0, |at| at + 1);
    let is_left = |p: &Point| !is_beyond(p, EXCLUDED[0]);
    let first = points[..last].iter().rposition(is_left);
    let first = first.map_or(0, |at| at + 1);
    let mut is_used: Vec<bool> = points
        .iter()
        .enumerate()
        .map(|(at, p)| (first..last).contains(&at) && is_inside(p))
        .collect();
    let mut law = power_law(&chosen(&is_used));
    let limits_of = |law: Option<[f64; 2]>| {
        let [low, high] = EXCLUDED.map(|offset| crossing(law?, flow, offset));
        Some([low?.extension, high?.extension])
    };
    let limits = limits_of(law);
    if let Some([low, high]) = limits {
        for (is_used, p) in is_used.iter_mut().zip(&points) {
            *is_used &= (low..=high).contains(&p.extension);
        }
        law = power_law(&chosen(&is_used));
    }
    let used = chosen(&is_used);
    let q = law.and_then(|law| crossing(law, flow, OFFSET));

    for (holds, text) in [
        (
            specimen.crack >= (CRACKS[0] - ROUNDING) * specimen.width
                && specimen.crack <= (CRACKS[1] + ROUNDING) * specimen.width,
            format!(
                "A crack from {} to {} of the width: {:.3}.",
                CRACKS[0],
                CRACKS[1],
                specimen.crack / specimen.width
            ),
        ),
        (
            specimen.net_thickness >= (LEAST_NET - ROUNDING) * specimen.thickness,
            format!(
                "A thickness between the side grooves of at least {LEAST_NET} of the whole: {:.3}.",
                specimen.net_thickness / specimen.thickness
            ),
        ),
    ] {
        check(Rule::Data, holds, text);
    }
    let count = used.len();
    check(
        Rule::Data,
        count >= FEWEST_POINTS,
        format!("At least {FEWEST_POINTS} points between the exclusion lines: {count}."),
    );
    for [from, to] in [[EXCLUDED[0], BETWEEN_ZONES], [BETWEEN_ZONES, EXCLUDED[1]]] {
        let count = used.iter().filter(|p| is_between(p, [from, to])).count();
        let mut text =
            format!("At least one point between the lines at {from} mm and {to} mm: {count}.");
        if count == 0 && to == EXCLUDED[1] {
            text += BROKEN;
        }
        check(Rule::Data, count >= 1, text);
    }
    if let (Some(q), Some([factor, exponent])) = (q, law) {
        if let Extension::FromCompliance { before_maximum } = extension {
            let before = points[..before_maximum]
                .iter()
                .filter(|p| p.j >= 0.4 * q.j && p.j <= q.j)
                .count();
            check(
                Rule::Data,
                before >= FEWEST_BEFORE[1],
                format!(
                    "At least {} points from 0.4 JQ to JQ, for the original crack size: {before}.",
                    FEWEST_BEFORE[1]
                ),
            );
        }
        check(
            Rule::Data,
            exponent < 1.,
            format!("An exponent of the power law below 1: {exponent:.3}."),
        );
        check(
            Rule::Own,
            exponent > 0.,
            format!("An exponent of the power law above 0: {exponent:.3}."),
        );
        let off = used
            .iter()
            .map(|p| (p.j / (factor * p.extension.powf(exponent))).ln().powi(2));
        let scatter = (off.sum::<f64>() / count as f64).sqrt();
        check(
            Rule::Own,
            scatter <= MOST_SCATTER,
            format!(
                "Points within {:.0} % of the power law: {:.1} %.",
                100. * MOST_SCATTER,
                100. * scatter
            ),
        );
        let least = 10. * q.j / flow;
        for (name, size) in [("thickness", thickness), ("ligament", ligament)] {
            check(
                Rule::Size,
                size > least,
                format!("A {name} above 10 JQ / flow stress = {least:.2} mm: {size:.2} mm."),
            );
        }
    } else {
        check(
            Rule::Data,
            false,
            format!("A power law that meets the line at {OFFSET} mm: there is none.{BROKEN}"),
        );
    }
    let most = 0.1 * (ligament * specimen.net_thickness).sqrt();
    if let Some((fronts, [first, last])) = fronts.zip(means) {
        if last.0 < first.0 {
            return Err("The last crack front is shorter than the first one.".into());
        }
        let found = first.0;
        check(
            Rule::Own,
            (found - known).abs() <= within,
            format!(
                "The first crack front within {within:.2} mm of the crack size of the specimen, \
                 {known:.2} mm: {found:.2} mm."
            ),
        );
        let growth = last.0 - first.0;
        let each = fronts[0].iter().zip(fronts[1]);
        let least = each
            .map(|(first, last)| last - first)
            .fold(f64::INFINITY, f64::min);
        check(
            Rule::Data,
            growth > 0. && least >= 0.5 * growth,
            format!(
                "Growth at each place of the crack front of at least half the mean, {growth:.2} mm: \
                 {least:.2} mm."
            ),
        );
        if let Some(end) = end {
            let most = (0.15 * growth).min(0.03 * ligament);
            check(
                Rule::Data,
                (end - growth).abs() <= most,
                format!(
                    "The extension at the end of the curve within {most:.2} mm of the growth between the \
                     crack fronts, {growth:.2} mm: {end:.2} mm."
                ),
            );
        }
        for ((_, off), name) in [(first, "first"), (last, "last")] {
            check(
                Rule::Data,
                off <= most,
                format!("The {name} crack front straight within {most:.2} mm: {off:.2} mm."),
            );
        }
    }

    let mut failed = checks.iter().filter(|check| !check.holds);
    let is_valid = failed.clone().next().is_none();
    let is_known = failed.all(|check| check.rule == Rule::Size);
    let j_q = q.filter(|_| is_known).map(|q| q.j);
    let j_ic = j_q.filter(|_| is_valid);
    let plane = metal.young / (1. - metal.poisson * metal.poisson);
    let slope = q
        .zip(law)
        .map(|(q, [_, exponent])| exponent * q.j / q.extension);
    let mut notes = vec![
        "This is an estimate from a simulation, and not a test result after the standard. The crack of a \
         simulation starts from a sharp notch and not from a fatigue crack, and how fast it grows depends \
         on the size of the elements or on the length scale of the model."
            .into(),
        "The construction follows ASTM E1820-21. Its rules on equipment, fatigue cracking, alignment, rate \
         and temperature are not checked."
            .into(),
        match extension {
            Extension::WithBlunting => {
                "The extension is taken to contain the blunting of the tip. If it is only the torn \
                 length, JQ is too high."
            }
            Extension::OnlyTearing => {
                "The extension is taken to be only the torn length, and J / (2 flow stress) is added for \
                 the blunting of the tip. If it contains blunting already, JQ is too low."
            }
            Extension::FromCompliance { .. } => {
                "The crack sizes are taken as estimates from the elastic compliance, and the original \
                 crack size is fitted to them. The standard then wants the measured compliance also in \
                 J; the J of a test that Studio calculates has the compliance of the formulas."
            }
        }
        .into(),
    ];
    if !matches!(extension, Extension::FromCompliance { .. }) {
        notes.push(
            "For an extension that does not come from the compliance, the standard also asks for a second \
             specimen, which is broken open after about 0.5 mm of growth. A simulation cannot give it."
                .into(),
        );
    }
    if let Some([low, high]) = limits_of(law) {
        let more = used
            .iter()
            .filter(|p| !(low..=high).contains(&p.extension))
            .count();
        if more > 0 {
            notes.push(format!(
                "The points are chosen once from the first power law, as the standard describes it. The \
                 second law would leave out {more} more."
            ));
        }
    }
    if let Some(slope) = slope {
        let holds = if slope < flow {
            "holds"
        } else {
            "does not hold"
        };
        notes.push(format!(
            "The edition of 2018 also asked for a slope of the power law at JQ below the flow stress. It \
             is {slope:.0} MPa against {flow:.0} MPa, so that {holds}."
        ));
    }
    Ok(Resistance {
        is_used,
        power_law: law,
        crossing: q,
        slope,
        j_q,
        j_ic,
        // From MPa sqrt(mm).
        k_j_ic: j_ic.map(|j| (plane * j / 1000.).sqrt()),
        checks,
        largest_j,
        limits,
        points,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEEL: Metal = Metal {
        yield_strength: 450.,
        ultimate_strength: 550.,
        young: 200_000.,
        poisson: 0.3,
    };
    const KINDS: [Kind; 3] = [Kind::Bend, Kind::Compact, Kind::Disk];

    fn specimen(kind: Kind) -> Specimen {
        Specimen {
            kind,
            width: 50.,
            crack: 27.5,
            thickness: 25.,
            net_thickness: 20.,
        }
    }

    const START: Point = Point {
        extension: 0.,
        j: 0.,
    };

    /// The start, and points on a power law, close together.
    fn curve([factor, exponent]: [f64; 2]) -> Vec<Point> {
        let extensions = (1..=60).map(|i| 0.03 * f64::from(i));
        let points = extensions.map(|x| Point {
            extension: x,
            j: factor * x.powf(exponent),
        });
        std::iter::once(START).chain(points).collect()
    }

    const STRAIGHT: Option<[&[f64]; 2]> = Some([&[27.5; 9], &[29.3; 9]]);

    /// For a curve with straight fronts that belong to it.
    fn ask_as(kind: Extension, specimen: &Specimen, curve: &[Point]) -> Resistance {
        let end = curve.last().map_or(0., |p| p.extension);
        let fronts: [&[f64]; 2] = [&[specimen.crack; 9], &[specimen.crack + end; 9]];
        resistance(specimen, &STEEL, curve, kind, Some(fronts), Vec::new()).unwrap()
    }

    fn ask(specimen: &Specimen, curve: &[Point]) -> Resistance {
        ask_as(Extension::WithBlunting, specimen, curve)
    }

    fn of(curve: &[Point]) -> Resistance {
        ask(&specimen(Kind::Compact), curve)
    }

    fn failed(result: &Resistance) -> Vec<&str> {
        let failed = result.checks.iter().filter(|check| !check.holds);
        failed.map(|check| check.text.as_str()).collect()
    }

    /// With an exponent of one half the crossing is the root of a quadratic equation.
    #[test]
    fn the_crossing_is_that_of_the_closed_form() {
        let result = of(&curve([200., 0.5]));
        let line = 2. * 500.;
        let root = (200. + (200_f64 * 200. + 4. * line * line * 0.2).sqrt()) / (2. * line);
        let q = result.crossing.unwrap();
        assert!((q.extension - root * root).abs() < 1e-9);
        assert!((q.j - 200. * root).abs() < 1e-6);
        assert!(failed(&result).is_empty(), "{:?}", failed(&result));
        assert_eq!(result.j_ic, Some(q.j));
        let k = (200_000. / 0.91 * q.j).sqrt() / 1000_f64.sqrt();
        assert!((result.k_j_ic.unwrap() - k).abs() < 1e-9);
        assert!((result.largest_j - 22.5 * 500. / 7.5).abs() < 1e-9);
        // Only what lies between the lines is used.
        for (point, is_used) in result.points.iter().zip(&result.is_used) {
            let offset = point.extension - point.j / line;
            assert_eq!(*is_used, (0.15..1.5).contains(&offset), "{point:?}");
        }
    }

    /// The nine reference data sets of ASTM, as evaluated in NIST IR 8421, tables 1 and 2: the power law and JQ.
    /// The flow stress follows from another column, `10 JQ / flow stress`. Two sets do not have it
    /// with enough digits, or at all.
    #[test]
    fn published_reference_sets_have_their_jq() {
        for (factor, exponent, size, truth) in [
            (123.6, 0.2960, 1.705, 85.3),
            (645.7, 0.762, 8.16, 442.1),
            (631.6, 0.751, 7.90, 427.7),
            (47.0, 0.268, 1.02, 32.4),
            (49.1, 0.282, 1.04, 33.3),
            (194.2, 0.486, 1.55, 104.2),
            (418.7, 0.453, 5.77, 302.7),
        ] {
            let q = crossing([factor, exponent], 10. * truth / size, OFFSET).unwrap();
            assert!((q.j / truth - 1.).abs() < 0.005, "{} {truth}", q.j);
        }
    }

    /// A crack that is not of size a0 at the start moves all extensions, and JIc with them.
    #[test]
    fn a_curve_that_does_not_start_at_zero_gives_no_jic() {
        for kind in [Extension::WithBlunting, Extension::OnlyTearing] {
            for (shift, holds) in [(-0.15, false), (-0.01, true), (0.01, true), (0.2, false)] {
                let mut shifted = curve([200., 0.5]);
                shifted.iter_mut().for_each(|p| p.extension += shift);
                let own = specimen(Kind::Compact);
                let found = resistance(&own, &STEEL, &shifted, kind, None, Vec::new()).unwrap();
                assert_eq!(found.j_ic.is_some(), holds, "{kind:?} {shift}");
                let failed = failed(&found);
                assert_eq!(failed.len(), usize::from(!holds), "{failed:?}");
                assert!(holds || failed[0].starts_with("A curve that starts where the crack"));
            }
        }
    }

    /// The original size is fitted, and then the growth between the fronts is that of the fitted curve.
    #[test]
    fn a_uniform_front_follows_the_fitted_crack_size() {
        let estimate = |shift: f64, j: f64| Point {
            extension: shift + j / 1000. + 2e-6 * j * j + 5e-8 * j * j * j,
            j,
        };
        let of = |shift: f64| {
            let points = (1..=50).map(|i| estimate(shift, 6. * f64::from(i)));
            let points: Vec<Point> = points.collect();
            let kind = Extension::FromCompliance { before_maximum: 40 };
            let own = specimen(Kind::Compact);
            resistance(&own, &STEEL, &points, kind, None, Vec::new()).unwrap()
        };
        let (right, shifted) = (of(0.), of(0.45));
        assert!(failed(&shifted).is_empty(), "{:?}", failed(&shifted));
        assert!((shifted.j_ic.unwrap() - right.j_ic.unwrap()).abs() < 1e-6);
        assert!(of(0.55).j_ic.is_none());
    }

    #[test]
    fn each_check_can_fail_alone() {
        let whole = curve([200., 0.5]);
        let offset = |p: &Point| p.extension - p.j / 1000.;
        let without = |is_out: &dyn Fn(&Point) -> bool| -> Vec<Point> {
            whole.iter().filter(|p| !is_out(p)).copied().collect()
        };
        let expect = |result: Resistance, text: &str| {
            let failed = failed(&result);
            assert!(
                failed.len() == 1 && failed[0].starts_with(text),
                "{text}: {failed:?}"
            );
            assert!(result.crossing.is_some() && result.j_ic.is_none() && result.k_j_ic.is_none());
        };
        let mut left = 0;
        let few = whole.iter().filter(|p| {
            left += usize::from(offset(p) > 0.15);
            offset(p) <= 0.15 || left % 13 == 1
        });
        expect(of(&few.copied().collect::<Vec<_>>()), "At least 5 points");
        expect(
            of(&without(&|p| (0.15..0.5).contains(&offset(p)))),
            "At least one point between the lines at 0.15",
        );
        expect(
            of(&without(&|p| offset(p) > 0.5)),
            "At least one point between the lines at 0.5",
        );
        let of_size = |change: &dyn Fn(&mut Specimen)| {
            let mut specimen = specimen(Kind::Compact);
            change(&mut specimen);
            ask(&specimen, &whole)
        };
        expect(
            of_size(&|s| (s.thickness, s.net_thickness) = (2., 2.)),
            "A thickness above",
        );
        // The points are cut off above the largest J, so the ligament needs a flat curve.
        let flat = curve([135., 0.1]);
        let small = Specimen {
            width: 7.4,
            crack: 5.17,
            ..specimen(Kind::Compact)
        };
        let small = ask(&small, &flat);
        assert_eq!(small.j_q, small.crossing.map(|q| q.j));
        expect(small, "A ligament above");
        expect(
            of(&curve([300., 1.01])),
            "An exponent of the power law below 1: 1.010",
        );
        assert!(of(&curve([300., 0.99])).j_ic.is_some());
        expect(
            of(&curve([90., -0.05])),
            "An exponent of the power law above 0: -0.050",
        );

        let ask = |fronts: Option<[&[f64]; 2]>| {
            let (specimen, kind) = (specimen(Kind::Compact), Extension::WithBlunting);
            resistance(&specimen, &STEEL, &whole, kind, fronts, Vec::new())
        };
        let straight = [27.5; 9];
        let bent = |middle: f64| {
            let mut bent = straight;
            bent[4] = middle;
            bent
        };
        let grown = |middle: f64| {
            let mut grown = [29.3; 9];
            grown[4] = middle;
            grown
        };
        assert!(ask(Some([&straight, &grown(31.3)])).unwrap().j_ic.is_some());
        let first = ask(Some([&bent(30.), &grown(31.3)])).unwrap();
        expect(first, "The first crack front straight within 2.12");
        let last = ask(Some([&straight, &grown(31.8)])).unwrap();
        expect(last, "The last crack front straight within 2.12");
        // A front that is the same everywhere has nothing to compare.
        let uniform = ask(None).unwrap();
        assert!(
            uniform.j_ic.is_some()
                && uniform.checks.len() + 5 == ask(STRAIGHT).unwrap().checks.len()
        );
        // Extensions in place of sizes, and a size just inside and outside the limit.
        expect(
            ask(Some([&[3.; 9], &[4.8; 9]])).unwrap(),
            "The first crack front within 0.50 mm of the crack size",
        );
        assert!(ask(Some([&[27.9; 9], &[29.7; 9]])).unwrap().j_ic.is_some());
        assert!(ask(Some([&[28.1; 9], &[29.9; 9]])).unwrap().j_ic.is_none());
        // Growth of 0.8 and 0.95 mm at an end, where the mean is a little below 1.8 mm.
        for (at_end, holds) in [(28.3, false), (28.45, true)] {
            let mut last = [29.3; 9];
            last[0] = at_end;
            let found = ask(Some([&straight, &last])).unwrap();
            assert_eq!(found.j_ic.is_some(), holds);
            if !holds {
                expect(found, "Growth at each place of the crack front");
            }
        }
        // The curve ends at 1.8 mm.
        for (grown, holds) in [(29., false), (29.1, true), (29.6, true), (29.7, false)] {
            let found = ask(Some([&straight, &[grown; 9]])).unwrap();
            assert_eq!(found.j_ic.is_some(), holds, "{grown}");
            if !holds {
                expect(found, "The extension at the end of the curve within");
            }
        }
        assert!(ask(Some([&straight; 2])).unwrap().j_q.is_none());
        assert!(ask(Some([&straight, &[29.3; 11]])).is_err());
        // One percent of this width is 0.25 mm, but half a millimetre is always allowed.
        let small = Specimen {
            width: 25.,
            crack: 13.75,
            ..specimen(Kind::Compact)
        };
        let fronts: Option<[&[f64]; 2]> = Some([&[14.15; 9], &[15.95; 9]]);
        let kind = Extension::WithBlunting;
        let small = resistance(&small, &STEEL, &whole, kind, fronts, Vec::new()).unwrap();
        assert!(small.j_ic.is_some(), "{:?}", failed(&small));
        for wrong in [f64::NAN, 0., 50., f64::INFINITY] {
            assert!(ask(Some([&straight, &bent(wrong)])).is_err(), "{wrong}");
        }
        assert!(ask(Some([&[27.5; 9], &[27.; 9]])).is_err());
        assert!(ask(Some([&[27.5; 8]; 2])).is_err());
    }

    /// The line for the blunting is already between the points and the extension of a test. J of `200 sqrt(t)`
    /// for the torn length `t` is 89.44 where 0.2 mm are torn.
    #[test]
    fn blunting_is_added_to_a_torn_length() {
        let torn = curve([200., 0.5]);
        let of = |curve: &[Point], kind| {
            let specimen = specimen(Kind::Compact);
            resistance(&specimen, &STEEL, curve, kind, STRAIGHT, Vec::new()).unwrap()
        };
        let found = of(&torn, Extension::OnlyTearing);
        let j = found.j_ic.unwrap();
        // The shifted points are not quite a power law.
        assert!((j / 89.44 - 1.).abs() < 0.02, "{j}");
        assert!((found.crossing.unwrap().extension - 0.2 - j / 1000.).abs() < 1e-9);
        assert!(found.checks.iter().any(|check| check
            .text
            .ends_with("between the crack fronts, 1.80 mm: 1.80 mm.")));
        let shifted: Vec<Point> = torn
            .iter()
            .map(|p| Point {
                extension: p.extension + p.j / 1000.,
                ..*p
            })
            .collect();
        assert_eq!(ask(&specimen(Kind::Compact), &shifted).j_ic, Some(j));
        let wrong = of(&torn, Extension::WithBlunting).j_ic.unwrap();
        assert!((wrong - 111.7).abs() < 0.1, "{wrong}");
    }

    /// NIST IR 8421, figure 12: the seven points of the fit, those before them, and the results. The
    /// ligament and the flow stress follow from figures 12 and 14 and table 1.
    #[test]
    fn a_published_curve_has_its_fit_and_its_jq() {
        let points = [
            (-0.16, 138.67),
            (-0.01, 161.25),
            (0.21, 184.86),
            (0.15, 210.60),
            (0.18, 236.46),
            (0.32, 271.63),
            (0.61, 337.19),
            (0.81, 371.86),
            (0.96, 409.00),
            (1.08, 443.13),
            (1.30, 479.50),
            (1.57, 511.75),
            (1.78, 538.18),
        ];
        let points = points.map(|(extension, j)| Point { extension, j });
        let own = Specimen {
            crack: 26.82,
            ..specimen(Kind::Compact)
        };
        let metal = Metal {
            yield_strength: 524.6,
            ultimate_strength: 524.6,
            ..STEEL
        };
        let fronts: [&[f64]; 2] = [&[26.82; 9], &[28.6; 9]];
        let kind = Extension::WithBlunting;
        let found = resistance(&own, &metal, &points, kind, Some(fronts), Vec::new()).unwrap();
        let near = |found: f64, truth: f64, by: f64| {
            assert!((found - truth).abs() <= by, "{found} {truth}");
        };
        let [factor, exponent] = found.power_law.unwrap();
        near(factor, 418.72, 0.3);
        near(exponent, 0.4531, 0.001);
        // The printed points are rounded.
        near(found.crossing.unwrap().j, 302.66, 0.4);
        // The curve of a real test may start off zero. That of a run must not.
        assert!(found.j_ic.is_none());
        assert_eq!(failed(&found).len(), 1, "{:?}", failed(&found));
        let [low, high] = found.limits.unwrap();
        near(low, 0.42, 0.005);
        near(high, 2.05, 0.005);
        near(found.largest_j, 1621.1, 0.5);
        // Of the law, which has the value JQ at 0.4885 mm.
        near(found.slope.unwrap(), 0.4531 * 302.66 / 0.4885, 1.);
        assert!(found
            .notes
            .iter()
            .any(|note| note.ends_with("so that holds.")));
        let expected: Vec<bool> = (0..13).map(|at| at > 5).collect();
        assert_eq!(found.is_used, expected);
        let texts: Vec<&str> = found.checks.iter().map(|c| c.text.as_str()).collect();
        assert!(texts.contains(&"At least one point between the lines at 0.15 mm and 0.5 mm: 2."));
        assert!(texts.contains(&"At least one point between the lines at 0.5 mm and 1.5 mm: 5."));
    }

    #[test]
    fn a_curve_that_falls_or_has_no_order_gives_no_jic() {
        let falling = of(&curve([90., -0.3]));
        assert!(falling.j_ic.is_none());
        // The right values at the wrong places, in an order that repeats with 60 points.
        let right = curve([200., 0.5]);
        let mixed: Vec<Point> = (0..60)
            .map(|i| Point {
                extension: right[i].extension,
                j: right[(i * 23 + 7) % 60].j,
            })
            .collect();
        let mixed = of(&mixed);
        assert!(mixed.j_ic.is_none());
        assert!(failed(&mixed)
            .iter()
            .any(|text| text.starts_with("Points within 10 %")));
        for (noise, holds) in [(0.09, true), (0.11, false)] {
            let mut noisy = right.clone();
            for (at, point) in noisy.iter_mut().enumerate() {
                point.j *= if at % 2 == 0 { 1. + noise } else { 1. - noise };
            }
            assert_eq!(of(&noisy).j_ic.is_some(), holds, "{noise}");
        }
    }

    /// A point that is too high at the first exclusion line lies on the other side of it. It is no point of the
    /// region, though its extension is between the limits.
    #[test]
    fn the_second_fit_takes_no_point_that_the_first_one_left_out() {
        let mut points = curve([200., 0.5]);
        let [low, _] = of(&points).limits.unwrap();
        let first = points.partition_point(|p| p.extension < low);
        points[first].j *= 1.2;
        let offset = points[first].extension - points[first].j / 1000.;
        assert!(offset < 0.15, "{offset}");
        let found = of(&points);
        assert!(!found.is_used[first] && found.is_used[first + 1]);
        assert!((found.j_ic.unwrap() - 111.65).abs() < 0.01);
    }

    /// One elimination and one new fit, and a note where the new law would leave out more.
    #[test]
    fn points_are_left_out_once() {
        let on_law = (1..35).map(|i| 0.05 * f64::from(i) + 0.01);
        let mut points: Vec<Point> = on_law
            .map(|x| Point {
                extension: x,
                j: 200. * x.sqrt(),
            })
            .collect();
        // All three lie between the lines. The first law leaves out the last two. The second one is lower and
        // would leave out the other.
        for (extension, j) in [(1.77, 280.), (1.85, 380.), (1.89, 420.)] {
            points.push(Point { extension, j });
        }
        let found = of(&points);
        assert_eq!(found.is_used[34..], [true, false, false]);
        assert!((found.limits.unwrap()[1] - 1.785).abs() < 2e-3);
        assert!((found.power_law.unwrap()[1] - 0.505).abs() < 2e-3);
        assert!(failed(&found).is_empty(), "{:?}", failed(&found));
        assert!(found
            .notes
            .iter()
            .any(|note| note.ends_with("would leave out 1 more.")));
    }

    #[test]
    fn an_early_point_with_a_low_j_does_not_count() {
        let mut points = curve([200., 0.5]);
        let early = Point {
            extension: 0.35,
            j: 60.,
        };
        points.insert(1, early);
        let found = of(&points);
        assert!(!found.is_used[1]);
        assert!((found.j_ic.unwrap() - 111.65).abs() < 0.01);
    }

    #[test]
    fn the_specimen_has_the_sizes_of_the_standard() {
        let of = |crack: f64, net_thickness: f64| {
            let own = Specimen {
                crack,
                net_thickness,
                ..specimen(Kind::Compact)
            };
            ask(&own, &curve([200., 0.5]))
        };
        for (crack, net, holds) in [
            (22.5, 25., true),
            (35., 18.75, true),
            (22.4, 25., false),
            (35.1, 25., false),
            (27.5, 18.7, false),
        ] {
            let found = of(crack, net);
            assert_eq!(found.j_ic.is_some(), holds, "{crack} {net}");
            assert_eq!(found.j_q.is_some(), holds);
        }
    }

    #[test]
    fn points_above_the_largest_j_are_left_out() {
        // The largest J is 150 here, and the curve goes up to 268.
        let short = Specimen {
            crack: 47.75,
            ..specimen(Kind::Compact)
        };
        let found = ask(&short, &curve([200., 0.5]));
        assert!((found.largest_j - 150.).abs() < 1e-9);
        assert!(found.is_used.iter().any(|used| *used));
        for (point, is_used) in found.points.iter().zip(&found.is_used) {
            assert!(!is_used || point.j <= 150.);
        }
    }

    #[test]
    fn a_curve_may_have_a_gap_after_its_start() {
        let whole = curve([200., 0.5]);
        let q = of(&whole).j_ic.unwrap();
        let late = whole.into_iter().filter(|p| p.j == 0. || p.j > 0.98 * q);
        assert!((of(&late.collect::<Vec<_>>()).j_ic.unwrap() - q).abs() < 1e-6);
    }

    /// Estimates that follow the equation of the fit, with a wrong first size.
    #[test]
    fn sizes_from_the_compliance_have_their_own_rules() {
        let estimate = |shift: f64, j: f64| Point {
            extension: shift + j / 1000. + 2e-6 * j * j + 5e-8 * j * j * j,
            j,
        };
        let estimates = |shift: f64| -> Vec<Point> {
            let all = (1..=50).map(|i| estimate(shift, 6. * f64::from(i)));
            all.collect()
        };
        let own = specimen(Kind::Compact);
        let ask = |points: &[Point], before_maximum: usize| {
            ask_as(Extension::FromCompliance { before_maximum }, &own, points)
        };
        let truth = ask(&estimates(0.), 40);
        assert!(failed(&truth).is_empty(), "{:?}", failed(&truth));
        let measured = of(&estimates(0.)).j_ic.unwrap();
        assert!((truth.j_ic.unwrap() - measured).abs() < 1e-6);
        let shifted = ask(&estimates(0.2), 40);
        assert!(failed(&shifted).is_empty(), "{:?}", failed(&shifted));
        assert!((shifted.j_ic.unwrap() - truth.j_ic.unwrap()).abs() < 1e-6);
        let plain = of(&estimates(0.2)).crossing.unwrap();
        assert!((plain.j - truth.j_ic.unwrap()).abs() > 10.);

        let expect = |points: &[Point], before: usize, text: &str| {
            let found = ask(points, before);
            assert!(found.j_q.is_none());
            let failed = failed(&found);
            assert!(failed.iter().any(|t| t.starts_with(text)), "{failed:?}");
        };
        // Points a little below 0.4 JQ do not count, those a little above do.
        for (part, holds) in [(0.39, false), (0.41, true)] {
            let mut late = vec![estimate(0., part * measured); 3];
            late.extend(estimates(0.).iter().filter(|p| p.j > measured));
            assert_eq!(ask(&late, 20).j_ic.is_some(), holds, "{part}");
            if !holds {
                expect(&late, 20, "At least 3 points from 0.4 JQ to JQ");
            }
        }
        expect(
            &estimates(0.6),
            40,
            "The fitted original crack size within 0.50",
        );
        expect(
            &estimates(0.),
            7,
            "At least 8 points before the maximum force",
        );
        let mut noisy = estimates(0.);
        for (at, p) in noisy.iter_mut().enumerate() {
            p.extension += if at % 2 == 0 { 0.4 } else { -0.4 };
        }
        expect(&noisy, 40, "A correlation above 0.96");
        expect(&estimates(0.), 0, "A correlation above 0.96");
        let kind = Extension::FromCompliance { before_maximum: 51 };
        let points = estimates(0.);
        assert!(resistance(&own, &STEEL, &points, kind, STRAIGHT, Vec::new()).is_err());
    }

    #[test]
    fn a_curve_without_a_crossing_has_no_jq() {
        let blunting: Vec<Point> = (1..20)
            .map(|i| Point {
                extension: 0.02 * f64::from(i),
                j: 20. * f64::from(i),
            })
            .collect();
        let result = of(&blunting);
        assert!(result.crossing.is_none() && result.j_ic.is_none());
        assert!(failed(&result)
            .iter()
            .any(|text| text.starts_with("A power law")));
        assert!(of(&[]).crossing.is_none());
        let of_curve = |curve: &[Point]| {
            let (specimen, kind) = (specimen(Kind::Bend), Extension::WithBlunting);
            resistance(&specimen, &STEEL, curve, kind, STRAIGHT, Vec::new())
        };
        assert!(of_curve(&[]).is_ok());
        let gap = [Point {
            extension: 0.1,
            j: f64::NAN,
        }];
        assert!(of_curve(&gap).is_err());
        let through = [Point {
            extension: 22.5,
            j: 1.,
        }];
        assert!(of_curve(&through).is_err());
    }

    /// The energy release is `P² / 2B` times the change of the compliance with the crack, and it is
    /// also `K² / E'`, in plane strain. The polynomials for both come from different fits.
    #[test]
    fn the_formulas_of_a_specimen_belong_together() {
        for kind in KINDS {
            let specimen = specimen(kind);
            for x in [0.45, 0.5, 0.55, 0.6, 0.65, 0.7] {
                let step = 1e-5;
                let more = specimen.compliance_shape(x + step);
                let change = (more - specimen.compliance_shape(x - step)) / (2. * step);
                let ratio = 0.5 * change / specimen.k_shape(x).powi(2);
                assert!((ratio - 1.).abs() < 0.0105, "{kind:?} {x} {ratio}");
            }
            // P. C. Paris, H. Ernst and C. E. Turner, ASTM STP 700 (1980): a force of the form
            // `b g(b) f(d)` ties the two factors together.
            for ligament in [0.3, 0.4, 0.5] {
                let [work, growth] = specimen.plastic_factors(ligament);
                let change = specimen.plastic_factors(ligament + 1e-6)[0] - work;
                let expected = work - 1. + ligament * change / 1e-6 / work;
                assert!(
                    (growth - expected).abs() < 0.01,
                    "{kind:?} {ligament} {expected}"
                );
            }
            // A deep crack in bending: K = 3.975 M / (B b^1.5), H. Tada et al., with M = P W, or P W for
            // the bend specimen with a span of 4 W.
            let deep = specimen.k_shape(1. - 1e-6) * 1e-6_f64.powf(1.5);
            assert!((deep / 3.975 - 1.).abs() < 0.005, "{kind:?} {deep}");
        }
    }

    /// Known values at half the width.
    #[test]
    fn stress_intensity_at_half_the_width() {
        for (kind, truth) in [
            (Kind::Bend, 10.65),
            (Kind::Compact, 9.659),
            (Kind::Disk, 10.17),
        ] {
            assert!((specimen(kind).k_shape(0.5) / truth - 1.).abs() < 1e-3);
        }
    }

    /// A plane strain model is stiffer than the standard assumes. All its displacement is elastic here.
    #[test]
    fn a_stiffness_that_does_not_fit_is_named() {
        let specimen = specimen(Kind::Compact);
        let plane = 200_000. / 0.91;
        let records = [0., 10_000., 20_000.].map(|force| Record {
            force,
            displacement: force * specimen.compliance_shape(0.55) / (plane * 24.),
            crack: 27.5,
        });
        let k = 20_000. * specimen.k_shape(0.55) / (500_f64 * 50.).sqrt();
        let right = j_of_test(&specimen, &STEEL, Stiffness::PlaneStrain, &records).unwrap();
        assert!((right.j[2] - k * k / plane).abs() < 1e-9 && right.notes.is_empty());
        let wrong = j_of_test(&specimen, &STEEL, Stiffness::Young, &records).unwrap();
        assert!(wrong.notes[0].contains("is 0.91 times") && wrong.check.holds && right.check.holds);
        let half = records.map(|record| Record {
            force: 0.5 * record.force,
            ..record
        });
        let half = j_of_test(&specimen, &STEEL, Stiffness::PlaneStrain, &half).unwrap();
        assert!(half.notes[0].contains("is 2.00 times") && !half.check.holds);
    }

    #[test]
    fn a_crack_outside_the_formulas_is_refused() {
        for (kind, inside, outside) in [
            (Kind::Bend, 0.9, 1.),
            (Kind::Compact, 0.97, 0.98),
            (Kind::Compact, 0.21, 0.19),
            (Kind::Disk, 0.79, 0.81),
        ] {
            let of = |x: f64| {
                let record = Record {
                    force: 1.,
                    displacement: 1.,
                    crack: 50. * x,
                };
                j_of_test(&specimen(kind), &STEEL, Stiffness::Young, &[record])
            };
            assert!(of(inside).is_ok() && of(outside).is_err(), "{kind:?}");
        }
    }

    #[test]
    fn j_of_a_test_has_an_elastic_and_a_plastic_part() {
        for kind in KINDS {
            let specimen = specimen(kind);
            let x = 27.5 / 50.;
            let effective = 25. - 25. / 25.;
            let plane = 200_000. / 0.91;
            let elastic =
                |force: f64| force * specimen.compliance_shape(x) / (200_000. * effective);
            let record = |force: f64, plastic: f64, crack: f64| Record {
                force,
                displacement: elastic(force) + plastic,
                crack,
            };
            let k = 20_000. * specimen.k_shape(x) / (500_f64 * 50.).sqrt();
            // First elastic, then flowing under the same force.
            let records = [(0., 0.), (20_000., 0.), (20_000., 0.4), (20_000., 1.)];
            let records = records.map(|(force, plastic)| record(force, plastic, 27.5));
            let found = j_of_test(&specimen, &STEEL, Stiffness::Young, &records).unwrap();
            assert!(found.notes.is_empty(), "{:?}", found.notes);
            let j = found.j;
            assert!((j[1] - k * k / plane).abs() < 1e-9);
            let factor = match kind {
                Kind::Bend => 1.9,
                _ => 2. + 0.522 * 0.45,
            };
            for (j, plastic) in [(j[2], 0.4), (j[3], 1.)] {
                let truth = factor * 20_000. * plastic / (22.5 * 20.);
                assert!((j - k * k / plane - truth).abs() < 1e-9, "{kind:?}");
            }
        }
    }

    /// One step with growth by hand: the factors 2.2349 and 1.342 belong to the ligament of 22.5 before the
    /// step, and the growth of 1 is divided by it too.
    #[test]
    fn a_step_with_growth_has_its_own_factors() {
        let specimen = specimen(Kind::Compact);
        let plane = 200_000. / 0.91;
        let record = |force: f64, plastic: f64, crack: f64| Record {
            force,
            displacement: force * specimen.compliance_shape(crack / 50.) / (200_000. * 24.)
                + plastic,
            crack,
        };
        let records = [record(20_000., 0., 27.5), record(18_000., 0.5, 28.5)];
        let found = j_of_test(&specimen, &STEEL, Stiffness::Young, &records).unwrap();
        assert!(found
            .notes
            .iter()
            .any(|note| note.contains("by up to 4.4 %")));
        let j = found.j;
        let k = 18_000. * specimen.k_shape(0.57) / (500_f64 * 50.).sqrt();
        // 2.2349 / 22.5 * 9500 / 20 * (1 - 1.342 / 22.5)
        assert!((j[1] - k * k / plane - 44.367).abs() < 1e-3, "{}", j[1]);
    }

    /// A rigid body that then flows with the force `P = c b^1.9`, for a ligament `b`, has the energy
    /// `P d` at the displacement `d`, whatever the way to it. So `J = 1.9 c b^0.9 d / B`, also when the
    /// crack has grown on the way.
    #[test]
    fn growth_is_corrected_as_a_perfectly_plastic_body_needs_it() {
        let specimen = Specimen {
            kind: Kind::Bend,
            width: 50.,
            crack: 25.,
            thickness: 1.,
            net_thickness: 1.,
        };
        // So stiff that nothing is elastic.
        let metal = Metal {
            young: 1e15,
            ..STEEL
        };
        let records: Vec<Record> = (0..=4000)
            .map(|i| {
                let displacement = 1e-3 * f64::from(i);
                let crack = 25. + 2. * displacement;
                Record {
                    force: 10. * (50. - crack).powf(1.9),
                    displacement,
                    crack,
                }
            })
            .collect();
        let j = j_of_test(&specimen, &metal, Stiffness::Young, &records)
            .unwrap()
            .j;
        let last = records[records.len() - 1];
        let ligament = 50. - last.crack;
        let truth = 1.9 * 10. * ligament.powf(0.9) * last.displacement;
        assert!(
            (j[j.len() - 1] / truth - 1.).abs() < 1e-3,
            "{} {truth}",
            j[j.len() - 1]
        );
        let wrong = [Record { crack: 60., ..last }];
        assert!(j_of_test(&specimen, &metal, Stiffness::Young, &wrong).is_err());
    }
}
