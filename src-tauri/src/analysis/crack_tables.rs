//! What a person reads about the cracks of a step: lists with units, definitions, and what was left
//! out.

use serde::Serialize;

use super::cracks::{
    add_gone, amounts, beyond, find, of_elements, Asked, Crack, Cracks, Damage, Points, Spread,
    Without,
};
use super::load::Loader;
use super::paths::GoOn;
use super::series::{Column, Series};
use super::solid::{By, Solid};
use crate::view::field::{Over, Reduce};
use crate::view::index::{Results, Shape, Step};
use crate::view::tensor::Choice;

/// Rows of a list. The sums have all.
const MOST_LISTED: usize = 200;

/// The cracks of a step, together.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Totals {
    pub cracks: usize,
    /// Those that close on themselves and so have no length.
    pub closed: usize,
    /// Of those that have a length. `None` when none of them has.
    pub longest: Option<f64>,
    /// Of all cracks with their branches. `None` when it is not known of each.
    pub length: Option<f64>,
    pub area: f64,
    pub volume: Option<f64>,
}

impl Totals {
    pub fn of(cracks: &[Crack]) -> Self {
        Self {
            cracks: cracks.len(),
            closed: cracks.iter().filter(|crack| crack.length.is_none()).count(),
            longest: match cracks {
                [] => Some(0.0),
                _ => cracks
                    .iter()
                    .filter_map(|crack| crack.length)
                    .reduce(f64::max),
            },
            length: cracks.iter().map(|crack| crack.with_branches).sum(),
            area: cracks.iter().map(|crack| crack.area).sum(),
            volume: cracks.iter().map(|crack| crack.volume).sum(),
        }
    }
}

/// The answer for one step.
#[derive(Debug, Serialize)]
pub struct Found {
    pub step: u64,
    pub totals: Totals,
    /// With the second limit.
    pub others: Option<Totals>,
    /// The longest ones, in the order of the rows of `list`.
    pub cracks: Vec<Crack>,
    pub spread: Spread,
    pub list: Series,
    /// What is left of the part.
    pub parts: Series,
    pub part_count: usize,
    /// Which elements count, in words.
    pub rule: String,
    /// What can make the numbers of this step mislead. They stand in the notes of the list too.
    pub doubts: Vec<&'static str>,
    /// As in [`Cracks::faces`], for the picture.
    #[serde(skip)]
    pub faces: Vec<(u32, u32)>,
}

pub fn unit_of(results: &Results, power: usize) -> Option<String> {
    let unit = match &results.shape {
        Shape::Mesh(mesh) => &mesh.length_unit,
        Shape::Grid(grid) => &grid.length_unit,
    };
    let unit = unit.as_ref()?;
    Some(format!("{unit}{}", ["", "", "²", "³"][power]))
}

/// The words for the limit, as "phi, above 0.95".
fn rule(results: &Results, damage: &Damage) -> Result<String, String> {
    let Damage::Value {
        field,
        reduce,
        is_above,
        limit,
        points,
        ..
    } = damage
    else {
        return Ok("that the run has taken out".into());
    };
    let known = (results.steps.iter()).find_map(|step| step.fields.get(field));
    let known = known.ok_or_else(|| format!("This run has no field {field:?}."))?;
    let choice = Choice::new(*reduce, known);
    let name = [field.as_str(), &choice.name].join(" ");
    let unit = choice.unit.unwrap_or_default();
    let side = if *is_above { "above" } else { "below" };
    let places = match (known.at, points) {
        (crate::view::index::At::Element | crate::view::index::At::Cell, _) => "",
        (_, Points::Any) => " at one of its points or more",
        (_, Points::Mean) => " in the mean of its points",
        (_, Points::All) => " at all of its points",
    };
    let text = format!("{} is {side} {limit:?} {unit}", name.trim());
    Ok(format!(
        "in which {}{places}, or that the run has taken out",
        text.trim()
    ))
}

/// The meaning of all numbers. They stand in every table of cracks.
pub fn define(results: &Results, asked: &Asked, series: &mut Series) -> Result<(), String> {
    let least = asked.least;
    let by = match asked.by {
        By::Faces => "a face",
        By::Edges => "an edge or a face",
        By::Corners => "a corner, an edge or a face",
    };
    series.note(format!(
        "A crack is a group of connected elements {}. It goes through at least {least} elements \
         along its length. Two elements are connected when they share {by}. All smaller groups are \
         spread damage.",
        rule(results, &asked.damage)?
    ));
    if asked.damage != Damage::Eroded {
        series.note("A value that equals the limit in seven digits is neither above nor below it.");
    }
    series.doubt(
        "Length: the longest of the shortest ways through the crack. It goes from element to element \
         over shared nodes, is pulled straight inside the crack, and ends at the outer edges of its \
         last elements, so it follows a curved crack. A crack that closes on itself has none. In a thick part it also goes across the \
         thickness. An end can be wrong by about one element.",
    );
    series.note(format!(
        "Length with branches: the same, and the way along each branch of {least} elements or more \
         to where it leaves the rest."
    ));
    series.doubt(
        "Area: that of the middle surface of the crack, one side of it, estimated from the faces \
         between the crack and other elements. Each piece of about 6 elements counts with its largest \
         flat section, so that the steps of the elements do not add to it. A piece with several sheets \
         or branches is divided further. Where one side of the crack is the outside of the part, as on \
         a plane of symmetry, that side counts too.",
    );
    series.note(
        "Thickness: volume by area. A ball or a cube is about 3 times as long as thick by this \
         measure. A group with a ratio near that is not thin, and may be spread damage that happens to \
         be connected.",
    );
    series.note("All sizes are those before any displacement.");
    if matches!(results.shape, Shape::Grid(_)) {
        series.note(
            "The grid ends at its borders. A crack that goes on at the other side counts twice.",
        );
    }
    Ok(())
}

/// All that can make the numbers of a step mislead, each once.
pub fn doubts(found: &Cracks) -> Vec<&'static str> {
    let mut all = found.doubts.clone();
    for doubt in found.cracks.iter().flat_map(Crack::doubts) {
        if !all.contains(&doubt) {
            all.push(doubt);
        }
    }
    all
}

/// What is missing in a step, for the notes.
pub fn without_number(amounts: &Option<Vec<f32>>, gone: &[bool]) -> usize {
    let all = amounts.iter().flatten().zip(gone);
    all.filter(|(x, is_gone)| !x.is_finite() && !**is_gone)
        .count()
}

/// What is eroded by a step. `None` when neither it nor an earlier one says so.
pub fn gone_by(results: &Results, solid: &Solid, step: u64) -> Result<Option<Vec<bool>>, String> {
    let mut gone = vec![false; solid.count];
    // What is gone does not come back, so the last step that says so has all.
    for known in results
        .steps
        .iter()
        .rev()
        .filter(|known| known.step <= step)
    {
        if add_gone(results, known.step, &mut gone)? {
            return Ok(Some(gone));
        }
    }
    Ok(None)
}

pub const NOT_ERODED: &str = "This run does not say which elements it has taken out by this step.";

/// What the cracks of a step were found from: a number for each element, unless only erosion counts,
/// and what is eroded by then.
type Source = (Option<Vec<f32>>, Vec<bool>);

/// The cracks of a step as they are drawn and listed.
pub fn cracks_in(
    results: &Results,
    solid: &Solid,
    asked: &Asked,
    step: u64,
    go_on: GoOn,
) -> Result<(Cracks, Source), String> {
    asked.check()?;
    let gone = gone_by(results, solid, step)?;
    if gone.is_none() && asked.damage == Damage::Eroded {
        return Err(NOT_ERODED.into());
    }
    let gone = gone.unwrap_or_else(|| vec![false; solid.count]);
    let amounts = amounts(results, step, &asked.damage)?;
    let limit = asked.limits().0;
    let marks = beyond(
        results,
        step,
        &asked.damage,
        amounts.as_deref(),
        limit,
        &gone,
    )?;
    let found = find(solid, asked, &marks, &gone, go_on)?;
    Ok((found, (amounts, gone)))
}

pub fn in_step(
    results: &Results,
    solid: &Solid,
    asked: &Asked,
    step: u64,
    go_on: GoOn,
) -> Result<Found, String> {
    let known = results.steps.iter().find(|known| known.step == step);
    let known = known.ok_or("There is no such step in this run.")?;
    let (found, (amounts, gone)) = cracks_in(results, solid, asked, step, go_on)?;
    let mut others = None;
    if let (Some(limit), Some(amounts)) = (asked.limits().1, &amounts) {
        let marks = beyond(results, step, &asked.damage, Some(amounts), limit, &gone)?;
        others = Some(Totals::of(
            &find(solid, asked, &marks, &gone, go_on)?.cracks,
        ));
    }
    let mut list = list(results, asked, known, &found.cracks)?;
    let missing = without_number(&amounts, &gone);
    if missing > 0 {
        list.doubt(format!(
            "{missing} elements have no number in this field and count as not damaged."
        ));
    }
    if let Err(why) = solid.whole() {
        list.doubt(format!("There is no volume and no thickness: {why}."));
    }
    let doubts = doubts(&found);
    for doubt in &doubts {
        list.doubt(*doubt);
    }
    let parts = parts(results, solid, asked, known, &found)?;
    let part_count = found.parts.list.len();
    Ok(Found {
        step,
        totals: Totals::of(&found.cracks),
        others,
        spread: found.spread,
        cracks: found.cracks.into_iter().take(MOST_LISTED).collect(),
        list,
        parts,
        part_count,
        rule: format!(
            "Elements {}. A crack goes through at least {} of them.",
            rule(results, &asked.damage)?,
            asked.least
        ),
        doubts,
        faces: found.faces,
    })
}

fn list(results: &Results, asked: &Asked, step: &Step, cracks: &[Crack]) -> Result<Series, String> {
    let unit = |power| unit_of(results, power);
    let plain = || Some(String::new());
    let mut columns = vec![
        Column::place("elements"),
        Column::place("elements along the length"),
        Column::new("length", unit(1)),
        Column::new("length with branches", unit(1)),
        Column::new("area", unit(2)),
        Column::new("volume", unit(3)),
        Column::new("thickness", unit(1)),
        Column::new("length by thickness", plain()),
        Column::place("tips"),
        Column::place("cuts the part"),
    ];
    for of in ["lowest", "highest", "middle", "normal", "direction"] {
        for axis in ["x", "y", "z"] {
            let unit = match of {
                "normal" | "direction" => plain(),
                _ => unit(1),
            };
            columns.push(Column::new(format!("{of} {axis}"), unit));
        }
    }
    columns.push(Column::new("farthest from the mean plane", unit(1)));
    columns.push(Column::place("lowest element"));
    let mut series = Series::new(format!("cracks in step {}", step.step), columns);
    define(results, asked, &mut series)?;
    for text in [
        "Normal: across the mean plane of the crack. There is none when less than three quarters of \
         its area look one way. Direction: along the largest extent in that plane. There is none when \
         the crack is about as wide as long.",
        "Tips: the two ends of the length, and one for each branch. A crack whose front is a line \
         through the part or around the crack has only the farthest places of it here.",
        "It cuts the part (1) when the rest falls in two pieces with 1 % of the volume or more each, \
         also if all other cracks were not there.",
        "Each row is one crack, the longest first.",
    ] {
        series.note(text);
    }
    for crack in cracks.iter().take(MOST_LISTED) {
        let none = || f64::NAN;
        let mut values = vec![
            crack.elements as f64,
            crack.along as f64,
            crack.length.unwrap_or_else(none),
            crack.with_branches.unwrap_or_else(none),
            crack.area,
            crack.volume.unwrap_or_else(none),
            crack.thickness.unwrap_or_else(none),
            crack.slenderness().unwrap_or_else(none),
            crack.tips.len() as f64,
            f64::from(u8::from(crack.cuts)),
        ];
        let [low, high] = crack.ends;
        let nowhere = [f64::NAN; 3];
        for vector in [
            low,
            high,
            crack.middle,
            crack.normal.unwrap_or(nowhere),
            crack.direction.unwrap_or(nowhere),
        ] {
            values.extend(vector);
        }
        values.push(crack.off_plane.unwrap_or(f64::NAN));
        values.push(f64::from(crack.element));
        series.rows.push(series.row(step.step, step.time, &values));
    }
    if cracks.len() > MOST_LISTED {
        series.doubt(format!(
            "Only the {MOST_LISTED} longest of {} cracks are listed.",
            cracks.len()
        ));
    }
    Ok(series)
}

/// One for each element, and their unit.
type Densities = (Vec<f32>, Option<String>);

/// The density of each element from its material, with its unit. `None` when a material has none, or when they do
/// not name the same unit.
fn given_density(results: &Results) -> Result<Option<Densities>, String> {
    let Shape::Mesh(mesh) = &results.shape else {
        return Ok(None);
    };
    let regions = Loader::new(results, mesh, &|| false).region_of_each()?;
    let known = mesh.materials.iter().flatten();
    let known = known.filter(|material| material.check_density().is_ok());
    let known: Vec<_> = known
        .filter_map(|own| Some((own.region, own.density?, &own.density_unit)))
        .collect();
    let Some((_, _, unit)) = known.first() else {
        return Ok(None);
    };
    if known.iter().any(|(_, _, other)| other != unit) {
        return Ok(None);
    }
    let of = |region: Option<i64>| {
        let own = known
            .iter()
            .find(|(own, ..)| own.is_some() && *own == region);
        let own = own.or(known.iter().find(|(own, ..)| own.is_none()));
        own.map(|(_, density, _)| *density as f32)
    };
    let each: Option<Vec<f32>> = match regions {
        Some(regions) => regions.into_iter().map(|region| of(Some(region))).collect(),
        None => of(None).map(|density| vec![density; mesh.element_count()]),
    };
    Ok(each.map(|each| (each, (*unit).clone())))
}

/// What is left of the part, the largest piece first.
fn parts(
    results: &Results,
    solid: &Solid,
    asked: &Asked,
    step: &Step,
    found: &Cracks,
) -> Result<Series, String> {
    let named = |quantity: &str| {
        let is_it =
            |field: &&crate::view::index::Field| field.quantity.as_deref() == Some(quantity);
        let mut fields = step.fields.iter();
        fields.find_map(|(name, field)| is_it(&field).then_some((name, field)))
    };
    let number =
        |name: &str, n| of_elements(results, step.step, name, Reduce::Component(n), Over::Mean);
    let density = named("density").filter(|(_, field)| field.width() == 1);
    // A run without such a field can name one density for each material.
    let given = match density.is_none() && solid.whole().is_ok() {
        true => given_density(results)?,
        false => None,
    };
    let velocity = named("velocity").filter(|(_, field)| field.width() == 3);
    let unit = |power| unit_of(results, power);
    let mut columns = vec![
        Column::place("elements"),
        Column::new("volume", unit(3)),
        Column::new("share of what is left", Some("%".into())),
    ];
    columns.extend(["x", "y", "z"].map(|axis| Column::new(format!("middle {axis}"), unit(1))));
    let mut numbers = Vec::new();
    let of_field = match (&density, solid.whole()) {
        (Some((name, field)), Ok(_)) => Some((number(name, 0)?, field.unit.clone())),
        _ => None,
    };
    let is_given = given.is_some();
    if let Some((all, own)) = of_field.or(given) {
        numbers.push(all);
        let own = own.zip(unit(3));
        columns.push(Column::new("mass", own.map(|(a, b)| format!("{a}·{b}"))));
        if let Some((name, field)) = &velocity {
            for (n, axis) in ["x", "y", "z"].into_iter().enumerate() {
                numbers.push(number(name, n)?);
                columns.push(Column::new(format!("velocity {axis}"), field.unit.clone()));
            }
        }
    }
    columns.push(Column::place("lowest element"));
    let title = format!("parts that are left in step {}", step.step);
    let mut series = Series::new(title, columns);
    let taken = match asked.without {
        Without::Cracks => "all cracks and all eroded elements",
        Without::Eroded => "all eroded elements",
    };
    series.note(format!(
        "A part is a group of elements that are connected over faces, after {taken} were taken out."
    ));
    let list = &found.parts.list;
    let small = list
        .iter()
        .filter(|(_, count, _)| *count < asked.least)
        .count();
    if small > 0 {
        series.note(format!(
            "{small} of {} parts have fewer than {} elements.",
            list.len(),
            asked.least
        ));
    }
    match (&density, &velocity) {
        (None, _) if !is_given => series.note(
            "There is no mass and no velocity: the run names no density, neither as a field nor for all materials.",
        ),
        (_, None) => series.note(
            "There is no velocity: the run names no field with the quantity \"velocity\".",
        ),
        _ => {}
    }
    if density.is_some() {
        series.note("Mass: the volume before any displacement times the density in this step.");
    } else if is_given {
        series.note(
            "Mass: the volume before any displacement times the density that the run names for the material.",
        );
    }
    if let Err(why) = solid.whole() {
        series.doubt(format!("There is no volume and no mass: {why}."));
    }
    // Sums over the elements of the parts that are listed.
    let shown = &list[..list.len().min(MOST_LISTED)];
    let place: std::collections::HashMap<u32, usize> = (shown.iter().enumerate())
        .map(|(n, part)| (part.0, n))
        .collect();
    let mut sums = vec![[0.0_f64; 8]; shown.len()];
    for (element, part) in found.parts.label.iter().enumerate() {
        let Some(n) = place.get(part) else { continue };
        let volume = solid.volume(element).unwrap_or(1.0);
        let middle = solid.middle(element);
        let mass = numbers
            .first()
            .map_or(0.0, |x| volume * f64::from(x[element]));
        let own = &mut sums[*n];
        own[0] += volume;
        own[4] += mass;
        for axis in 0..3 {
            own[1 + axis] += volume * middle[axis];
            own[5 + axis] += numbers
                .get(1 + axis)
                .map_or(0.0, |x| mass * f64::from(x[element]));
        }
    }
    let whole: f64 = list
        .iter()
        .map(|part| part.2.unwrap_or(part.1 as f64))
        .sum();
    for ((part, count, volume), sums) in shown.iter().zip(&sums) {
        let mut values = vec![
            *count as f64,
            volume.unwrap_or(f64::NAN),
            100.0 * sums[0] / whole,
        ];
        values.extend([1, 2, 3].map(|n| sums[n] / sums[0]));
        if !numbers.is_empty() {
            values.push(sums[4]);
        }
        if numbers.len() > 1 {
            values.extend([5, 6, 7].map(|n| sums[n] / sums[4]));
        }
        values.push(f64::from(*part));
        series.rows.push(series.row(step.step, step.time, &values));
    }
    if list.len() > MOST_LISTED {
        series.doubt(format!(
            "Only the {MOST_LISTED} largest of {} parts are listed.",
            list.len()
        ));
    }
    Ok(series)
}
