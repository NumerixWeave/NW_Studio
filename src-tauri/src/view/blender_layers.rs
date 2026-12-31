//! Two selections of elements as files for NW Blender, which it calls layers.
//!
//! The cache is a folder with `layers.json` and one NPZ file for each step. A file has the outside of
//! the elements beyond the first limit, of those beyond the second, and of those beyond both, as
//! triangles, and the edges of the whole part as lines. NW Blender draws the first three as
//! translucent layers, which it cuts open at a plane, and the edges as they are. The text of each
//! picture comes from here, because only Studio knows the limits and the units.

use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

use super::blender_cache::{file_failed, npy, rounded, write_file, Written};
use super::deformed::Moving;
use super::field::{Over, Reduce};
use super::index::{Results, Shape};
use super::open::{Opened, MAX_TRIANGLES};
use super::surface::{Cut, Elements, Surface, NONE, TOO_MANY};
use super::tensor::Choice;
use crate::analysis::cracks::of_elements;
use crate::analysis::values::Limit;

/// NW Blender takes no longer line.
const MOST_LETTERS: usize = 100;
/// Lines of the outline in all steps together. A rough surface has a sharp edge at every element,
/// which shows no shape and would keep Blender busy.
const MOST_LINES: usize = 200_000;

/// Elements whose value lies beyond a limit. The value is that of the picture: of the mean of the
/// integration points, or the mean over the nodes.
#[derive(Debug, Clone, Deserialize)]
pub struct Beyond {
    pub field: String,
    pub reduce: Reduce,
    pub is_above: bool,
    pub limit: f64,
}

/// What the window asks for.
#[derive(Debug, Clone, Deserialize)]
pub struct Cutaway {
    pub limits: [Beyond; 2],
    /// A line about what is alike in all pictures, or empty.
    pub about: String,
}

#[derive(Debug, Clone)]
pub struct Layers {
    pub cutaway: Cutaway,
    pub cut: Option<Cut>,
    pub without_eroded: bool,
}

/// The colours of the two layers, as NW Blender has them for a palette.
pub(crate) fn colours_of(palette: Option<&str>) -> [&'static str; 2] {
    match palette {
        Some("alternate") => ["Green", "Purple"],
        _ => ["Orange", "Blue"],
    }
}

impl Beyond {
    /// The elements beyond the limit, and what is known of all that count.
    fn marks(
        &self,
        run: &Opened,
        step: u64,
        alive: Option<&[bool]>,
    ) -> Result<(Vec<bool>, Known), String> {
        let results = &run.results;
        let limit = Limit::new(self.limit, results.field(step, &self.field)?);
        let numbers = of_elements(results, step, &self.field, self.reduce, Over::Mean)?;
        let mut known = Known::default();
        let mut marks = Vec::with_capacity(numbers.len());
        for (element, x) in numbers.into_iter().enumerate() {
            let is_alive = alive.is_none_or(|alive| alive[element]);
            let is_beyond = match self.is_above {
                true => limit.is_exceeded_by(x.into()),
                false => limit.is_above(x.into()),
            };
            marks.push(is_alive && is_beyond);
            if !is_alive {
                continue;
            }
            known.without += usize::from(x.is_nan());
            if x.is_finite() {
                let [low, high] = known.range.unwrap_or([x; 2]);
                known.range = Some([low.min(x), high.max(x)]);
            }
        }
        known.beyond = marks.iter().filter(|is_in| **is_in).count();
        Ok((marks, known))
    }

    /// The name of the number, the side of the limit, and the unit, which can be missing.
    fn words(
        &self,
        results: &Results,
        step: u64,
    ) -> Result<(String, String, Option<String>), String> {
        let choice = Choice::new(self.reduce, results.field(step, &self.field)?);
        let name = match choice.name.is_empty() {
            true => self.field.clone(),
            false => format!("{}, {}", self.field, choice.name),
        };
        let side = if self.is_above { "above" } else { "below" };
        let unit = choice.unit.map(|unit| match unit.as_str() {
            "" | "1" | "-" => String::new(),
            unit => format!(" {unit}"),
        });
        Ok((name, format!(" {side} {}", short(self.limit)), unit))
    }

    /// For the window: in which of the steps no element is beyond the limit, and what would be possible
    /// there; and in which steps elements have no number, which are not drawn.
    fn notes(&self, results: &Results, known: &[(u64, Known)]) -> Result<Vec<String>, String> {
        let Some((first, _)) = known.first() else {
            return Ok(Vec::new());
        };
        let (name, side, unit) = self.words(results, *first)?;
        let unit = unit.unwrap_or_default();
        let place = |some: &[&(u64, Known)]| match known.len() {
            1 => format!("in step {first}"),
            steps => {
                let named = some.iter().take(5).map(|(step, _)| step.to_string());
                let named = named.collect::<Vec<_>>().join(", ");
                let more = if some.len() > 5 { ", …" } else { "" };
                format!("in {} of {steps} steps ({named}{more})", some.len())
            }
        };
        let of = |is_it: fn(&Known) -> bool| -> Vec<_> {
            known.iter().filter(|(_, known)| is_it(known)).collect()
        };
        let mut all = Vec::new();
        let empty = of(|known| known.beyond == 0 && !known.has_no_numbers());
        if !empty.is_empty() {
            let ranges = empty.iter().filter_map(|(_, known)| known.range);
            let range = ranges.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
            let there = if empty.len() > 1 { " there" } else { "" };
            let range = match (range, self.is_above) {
                (Some([low, high]), true) => {
                    format!("the highest mean{there} is {high}{unit}, the lowest {low}{unit}")
                }
                (Some([low, high]), false) => {
                    format!("the lowest mean{there} is {low}{unit}, the highest {high}{unit}")
                }
                (None, _) => "none is left".into(),
            };
            let place = place(&empty);
            all.push(format!(
                "No element has {name}{side}{unit} {place}; {range}."
            ));
        }
        let nowhere = of(Known::has_no_numbers);
        if !nowhere.is_empty() {
            all.push(format!(
                "No element has a number for {name} {}.",
                place(&nowhere)
            ));
        }
        let some = of(|known| known.without > 0 && !known.has_no_numbers());
        if let Some(most) = some.iter().map(|(_, known)| known.without).max() {
            let up_to = if some.len() > 1 { "Up to " } else { "" };
            let elements = if most == 1 {
                "element has"
            } else {
                "elements have"
            };
            let place = place(&some);
            all.push(format!(
                "{up_to}{most} {elements} no number for {name} {place}, so nobody knows whether it is \
                 {}{unit} there.",
                side.trim()
            ));
        }
        Ok(all)
    }
}

/// What a step has of the number of a limit.
#[derive(Debug, Clone, Copy, Default)]
struct Known {
    /// Elements beyond the limit.
    beyond: usize,
    /// The lowest and the highest number.
    range: Option<[f32; 2]>,
    /// Elements without a number.
    without: usize,
}

impl Known {
    fn has_no_numbers(&self) -> bool {
        self.beyond == 0 && self.range.is_none() && self.without > 0
    }

    /// For the line of the limit in the caption.
    fn words(&self) -> String {
        match self.without {
            _ if self.has_no_numbers() => ": no numbers".into(),
            0 if self.beyond == 0 => ": no element".into(),
            0 => String::new(),
            count if self.beyond == 0 => format!(": no element, {count} without a number"),
            count => format!(", {count} without a number"),
        }
    }
}

const TOO_MUCH: &str = "which is too much for Blender. Take other limits, or one step.";

/// The advice for a cut or eroded elements in the window does not help here.
fn of_layers(problem: String) -> String {
    match problem == TOO_MANY {
        true => format!("The elements beyond the limits have too many faces, {TOO_MUCH}"),
        false => problem,
    }
}

/// All digits, without a fraction of zero.
fn short(x: f64) -> String {
    let text = json!(x).to_string();
    text.strip_suffix(".0").map(String::from).unwrap_or(text)
}

/// One line that NW Blender takes: `name` is made shorter until `rest` has room. Signs that cannot be
/// printed would be refused.
fn line(name: &str, rest: &str) -> String {
    let clean = |text: &str| -> String {
        let is_hidden = |c: char| matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
        let seen = text.chars().filter(|c| !is_hidden(*c));
        seen.map(|c| {
            if c.is_control() || c.is_whitespace() {
                ' '
            } else {
                c
            }
        })
        .collect()
    };
    let (name, rest) = (clean(name), clean(rest));
    let room = MOST_LETTERS.saturating_sub(rest.chars().count()).max(1);
    let name = match name.chars().count() > room {
        true => name.chars().take(room - 1).chain(['…']).collect(),
        false => name,
    };
    format!("{name}{rest}").chars().take(MOST_LETTERS).collect()
}

/// Write the elements beyond both limits in each of `steps`. Only one step is in memory at a time.
/// `before_step` can end the work.
pub(super) fn write(
    run: &Opened,
    layers: &Layers,
    moving: Option<&Moving>,
    steps: &[u64],
    colours: [&str; 2],
    folder: &Path,
    mut before_step: impl FnMut(usize) -> Result<(), String>,
) -> Result<Written, String> {
    let results = &run.results;
    let Shape::Mesh(mesh) = &results.shape else {
        return Err("Only meshes can be drawn with Blender.".into());
    };
    let limits = &layers.cutaway.limits;
    if steps.is_empty() {
        return Err("There is no step to draw.".into());
    }
    if limits.iter().any(|one| !one.limit.is_finite()) {
        return Err("Both limits must be numbers.".into());
    }
    let whole = run.outer_surface()?;
    let points = results.points(mesh)?;
    let elements = Elements::read(results, mesh)?;
    let mut written = Written::around(run.ends(&points)?);
    written.cut = Some(match layers.cut {
        Some(cut) if cut.axis > 2 || !cut.at.is_finite() => {
            return Err("This is not a cut across x, y or z.".into())
        }
        Some(cut) => json!({
            "axis": (["x", "y", "z"][cut.axis]),
            "at": written.place(cut.axis, cut.at),
            "keep": if cut.above { "above" } else { "below" },
        }),
        None => json!("none"),
    });
    let mut edges = whole.sharp_edges(&points);
    if edges.len() * steps.len() > MOST_LINES {
        edges.clear();
    }

    let mut frames = Vec::new();
    let mut count = 0;
    let mut known = [Vec::new(), Vec::new()];
    for (index, step) in steps.iter().enumerate() {
        before_step(index)?;
        let alive = match layers.without_eroded {
            true => results.alive(*step)?,
            false => None,
        };
        let mut marks = [Vec::new(), Vec::new()];
        for ((marks, limit), known) in marks.iter_mut().zip(limits).zip(&mut known) {
            let found;
            (*marks, found) = limit.marks(run, *step, alive.as_deref())?;
            known.push((*step, found));
        }
        let [one, other] = marks;
        let both = one.iter().zip(&other).map(|(a, b)| *a && *b).collect();
        let mut arrays = Vec::new();
        let mut counts = [0; 3];
        let names = [
            ("points0", "faces0"),
            ("points1", "faces1"),
            ("overlap_points", "overlap_faces"),
        ];
        for ((names, marks), own) in names.iter().zip([one, other, both]).zip(&mut counts) {
            *own = marks.iter().filter(|is_in| **is_in).count();
            let (places, triangles) = match own {
                0 => Default::default(),
                _ => {
                    let surface = whole
                        .of_shown(results, &elements, &points, &marks)
                        .map_err(of_layers)?;
                    triangles_of(run, &surface, &points, moving, *step)?
                }
            };
            // Blender holds the triangles of all steps at once.
            count += triangles.len();
            if count > MAX_TRIANGLES {
                return Err(format!(
                    "The elements beyond the limits have more than {MAX_TRIANGLES} triangles in all \
                     steps together, {TOO_MUCH}"
                ));
            }
            arrays.push((names.0, places_of(&written, &places)));
            let rows = triangles.iter().flatten().map(|x| x.to_le_bytes());
            arrays.push((names.1, npy("<i4", [triangles.len(), 3], rows)));
        }
        if !edges.is_empty() {
            let own = match (&alive, moving) {
                // A node of eroded elements only can have any displacement.
                (Some(alive), Some(_)) => {
                    let is_left = elements.nodes_of(results, mesh, alive)?;
                    let is_left = |edge: &&[u32; 2]| edge.iter().all(|n| is_left[*n as usize]);
                    edges.iter().filter(is_left).copied().collect()
                }
                _ => edges.clone(),
            };
            let ends = ends_of(run, &own, &points, moving, *step)?;
            arrays.push(("outline_points", places_of(&written, &ends)));
            let numbers = (0..ends.len() as i32).map(i32::to_le_bytes);
            arrays.push(("outline_lines", npy("<i4", [own.len(), 2], numbers)));
        }
        let name = format!("{index}.npz");
        write_file(&folder.join(&name), &arrays)?;

        let gone = alive.iter().flatten().filter(|is_alive| !**is_alive);
        let mut caption = vec![line(&first_line(results, *step, gone.count()), "")];
        if !layers.cutaway.about.trim().is_empty() {
            caption.push(line(&layers.cutaway.about, ""));
        }
        for ((limit, colour), known) in limits.iter().zip(colours).zip(&known) {
            let (name, mut rest, unit) = limit.words(results, *step)?;
            rest.push_str(unit.as_deref().unwrap_or(" (no unit named)"));
            rest.push_str(&known[index].1.words());
            caption.push(line(&format!("{colour}: {name}"), &rest));
        }
        let about = if edges.is_empty() {
            ""
        } else {
            " Gray: edges of the whole part."
        };
        caption.push(format!(
            "White outline: both.{about} An element counts with its mean."
        ));
        frames.push(json!({
            "frame": index + 1,
            "time": time_of(results, *step),
            "file": name,
            "counts": counts[..2],
            "overlap": counts[2],
            "caption": caption.join("\n"),
        }));
    }
    for (limit, known) in limits.iter().zip(&known) {
        for note in limit.notes(results, known)? {
            // The two limits can be of the same number.
            if !written.notes.contains(&note) {
                written.notes.push(note);
            }
        }
    }
    if known.iter().flatten().all(|(_, known)| known.beyond == 0) {
        return Err(format!(
            "There is nothing to draw. {}",
            written.notes.join(" ")
        ));
    }
    let manifest = json!({
        "fields": limits.each_ref().map(|limit| &limit.field),
        "reducer": "mean of each element",
        "frames": frames,
        // Studio always sends a camera, but the format wants one from the first frame on.
        "regions": [{"frame": 1, "time": 0, "center": [0, 0, 0], "extent": 3.2}],
    });
    std::fs::write(folder.join("layers.json"), manifest.to_string()).map_err(file_failed)?;
    Ok(written)
}

fn time_of(results: &Results, step: u64) -> Option<f64> {
    let known = results.steps.iter().find(|known| known.step == step);
    known.and_then(|known| known.time)
}

fn first_line(results: &Results, step: u64, gone: usize) -> String {
    let mut text = format!("Cutaway, step {step}");
    if let Some(time) = time_of(results, step) {
        text.push_str(&format!(", time {}", short(rounded(time))));
    }
    match gone {
        0 => {}
        1 => text.push_str(", 1 eroded element left out"),
        _ => text.push_str(&format!(", {gone} eroded elements left out")),
    }
    text
}

/// The places of both ends of each edge.
fn ends_of(
    run: &Opened,
    edges: &[[u32; 2]],
    points: &[[f32; 3]],
    moving: Option<&Moving>,
    step: u64,
) -> Result<Vec<[f64; 3]>, String> {
    let ends = edges.iter().flatten();
    let mut ends: Vec<_> = ends.map(|n| points[*n as usize].map(f64::from)).collect();
    if let Some(moving) = moving {
        let corners: Vec<[u32; 4]> = edges.iter().map(|[a, b]| [*a, *b, *b, *b]).collect();
        let shift = shift_of(run, moving, step, &corners)?;
        for (ends, shift) in ends.chunks_exact_mut(2).zip(shift.chunks_exact(12)) {
            for (end, by) in ends.iter_mut().zip(shift.chunks_exact(3)) {
                move_by(end, moving.factor, by);
            }
        }
    }
    Ok(ends)
}

fn shift_of(
    run: &Opened,
    moving: &Moving,
    step: u64,
    corners: &[[u32; 4]],
) -> Result<Vec<f32>, String> {
    run.shift(step, &moving.field, corners)?
        .ok_or_else(|| format!("The part cannot be deformed in step {step}."))
}

fn move_by(place: &mut [f64; 3], factor: f64, by: &[f32]) {
    (place.iter_mut().zip(by)).for_each(|(x, by)| *x += factor * f64::from(*by));
}

type Triangles = (Vec<[f64; 3]>, Vec<[i32; 3]>);

/// The corners of a surface, each once, and its triangles.
fn triangles_of(
    run: &Opened,
    surface: &Surface,
    points: &[[f32; 3]],
    moving: Option<&Moving>,
    step: u64,
) -> Result<Triangles, String> {
    let shift = moving
        .map(|moving| shift_of(run, moving, step, &surface.corners))
        .transpose()?;
    let factor = moving.map_or(0.0, |moving| moving.factor);
    let mut known: HashMap<u32, i32> = HashMap::new();
    let (mut places, mut triangles) = (Vec::new(), Vec::new());
    for (face, corners) in surface.corners.iter().enumerate() {
        let mut own = [0; 4];
        for (corner, node) in corners
            .iter()
            .enumerate()
            .filter(|(_, node)| **node != NONE)
        {
            own[corner] = *known.entry(*node).or_insert_with(|| {
                let mut place = points[*node as usize].map(f64::from);
                if let Some(shift) = &shift {
                    move_by(&mut place, factor, &shift[12 * face + 3 * corner..][..3]);
                }
                places.push(place);
                places.len() as i32 - 1
            });
        }
        triangles.push([own[0], own[1], own[2]]);
        if corners[3] != NONE {
            triangles.push([own[0], own[2], own[3]]);
        }
    }
    Ok((places, triangles))
}

/// Places of the run in the coordinates of the files.
fn places_of(written: &Written, places: &[[f64; 3]]) -> Vec<u8> {
    let numbers = places.iter().flat_map(|place| {
        [0, 1, 2].map(|axis| (written.place(axis, place[axis]) as f32).to_le_bytes())
    });
    npy("<f4", [places.len(), 3], numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_many_faces_have_an_advice_that_helps_a_cutaway() {
        let advice = of_layers(TOO_MANY.into());
        assert!(advice.contains("Take other limits, or one step.") && !advice.contains("cut"));
        assert_eq!(of_layers("Stopped.".into()), "Stopped.");
    }
}
