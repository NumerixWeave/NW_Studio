//! J of a crack that has no sharp faces in the mesh: one of eroded elements, of a phase field, or of any
//! other damage that "Cracks" finds.
//!
//! `window` finds the elements that J can be taken from, and `fracture::far` has the integral. Here the crack
//! is followed over the steps, and all signs that J does not hold are looked at. There is no J for a step with
//! one of them.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError};

use super::body::{cross, dot, length, minus, plus_times, Vector};
use super::compared;
use super::crack_tables::{cracks_in, gone_by};
use super::cracks::{self, beyond, Crack, Cracks, Damage};
use super::forces::Balance;
use super::fracture::far::{apart, constraint, flux, free_force, look, Flux, Look, Part};
use super::fracture::{limit_of_energy, Material, Reader, Stress as Kind};
use super::inputs::Inputs;
use super::job::{complete, listed, over_some, Job, Problem, Progress};
use super::load::Loader;
use super::paths::GoOn;
use super::question::Possible;
use super::series::{Checked, Column, Notes, Row, Series, Single, Status};
use super::sharp_crack::{
    are_equal, bytes_of, effort, negative, Basis, Before, Missing, Said, Stiffness, ROUNDING,
};
use super::solid::Solid;
use super::units;
use super::window::{edge_near, entered, short, shown, Circles, Entered, Frame, Seen, Window};
use super::window::{APART, LEAST_DISTANCES};
use crate::view::facts::Law;
use crate::view::index::Step;

/// More circles than any mesh has room for.
const MOST_DISTANCES: usize = 50;
/// Largest less smallest J of the distances, as a part of their mean. A phase field solution with a crack
/// that grows had 3 %, one of eroded elements 0.1 %.
const MOST_SPREAD: f64 = 0.05;
/// The part of J that the stress and strain of damaged elements behind the end may carry. From the first on it is said,
/// and above the second the crack does not count as open: J of the band is then below that of an open crack by about 0.4
/// times this part. The first is also the limit where J cannot have them, see [`Part::Damaged`].
const DAMAGED: [f64; 2] = [0.02, 0.1];
/// From this part of J on the table says what the inertia and the kinetic energy of damaged elements would add.
const LEFT_OUT: f64 = 0.02;
/// The part of the mass within a circle that damaged elements may hold. A band behind a steady crack that moves with the
/// body adds up to -0.11 times its part of the mass to J at 0.4 of the speed of shear waves, and -0.2 times at 0.5. So
/// without it J is up to 2 % too high with the first, from which on it is said, and up to 5 % with the second, above which
/// there is no J. A band that seems to add more than its mass can rings.
const DAMAGED_MASS: [f64; 2] = [0.1, 0.25];
/// The same as [`DAMAGED`] for what the mass within the circles adds. The damaged elements and those next to the end are
/// not in it.
const MOST_INERTIA: f64 = 0.1;
/// The same for a load on nodes within the circles. The first is said, the second refused.
const LOAD: [f64; 2] = [0.01, 0.05];
/// Speed of the crack as a part of that of shear waves. From the first one on the error is said. From the second one
/// on there is no K, and without the velocities no J.
const FAST: [f64; 2] = [0.1, 0.3];
/// Without the kinetic energy J of a steady crack is too high by the first times the square of that part and the
/// second times its fourth power: 2 % at 0.3, 4 % at 0.4 and 8 % at 0.5.
const KINETIC: [f64; 2] = [0.22, 0.34];
/// A speed is taken over so many elements of growth, had the crack the second speed.
const LEAST_WAY: f64 = 4.;
/// Width of the band by the length of the crack, from which on the error of a slot is said, and is a warning.
const WIDE: [f64; 2] = [0.03, 0.1];
/// Force left on free nodes, as a part of the forces there: a load. The first is said, the second refused.
const FREE_FORCE: [f64; 2] = [0.01, 0.05];
/// The growth is known to so many radians at best: 2 degrees.
const LEAST_TURN: f64 = 0.035;
/// The crack may leave the growth by 10 degrees.
const MOST_TURN: f64 = 0.175;
/// J may change by this part when the growth is turned by as much as it is uncertain.
const MOST_CHANGE: f64 = 0.05;
/// The stress may be off by this part from that of the strain, over all elements that J is taken from.
const MOST_LOSS: f64 = 0.05;
/// The plane of symmetry ahead of the crack may move by this part of the largest displacement.
const MOST_OPENING: f64 = 1e-3;
/// A step with less than this part of the largest J has less than 1 % of the load, and does not show how the crack is
/// loaded.
const LEAST_J: f64 = 1e-4;
/// Below this the displacement gradient of a run with large deformation is small enough for K.
const SMALL_GRADIENT: f64 = 0.01;

/// A crack of the list in the window.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Which {
    pub step: u64,
    /// Its lowest element, as in [`Crack::element`].
    pub element: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asked {
    pub cracks: cracks::Asked,
    pub crack: Which,
    /// `None` while the user has not said it.
    #[serde(default)]
    pub growth: Option<Vector>,
    #[serde(default)]
    pub is_half: Option<bool>,
    #[serde(default)]
    pub is_plane_stress: Option<bool>,
    /// At how many distances from the end of the crack, at most.
    pub distances: usize,
    /// None is farther out, in the unit of the mesh.
    #[serde(default)]
    pub farthest: Option<f64>,
    /// A row for each distance in one step, in place of a row for each step.
    #[serde(default)]
    pub is_by_distance: bool,
}

/// The crack in the step in which it was chosen.
pub struct Chosen {
    /// Rising.
    members: Vec<u32>,
    crack: Crack,
}

/// The last one, because each answer of the user asks for it again.
pub type Last = Option<(cracks::Asked, Which, Result<Arc<Chosen>, String>)>;

fn chosen(inputs: &Inputs, solid: &Solid, asked: &Asked) -> Result<Arc<Chosen>, String> {
    let mut last = (inputs.run.far_crack.lock()).unwrap_or_else(PoisonError::into_inner);
    if let Some((cracks, which, known)) = last.as_ref() {
        if (cracks, which) == (&asked.cracks, &asked.crack) {
            return known.clone();
        }
    }
    let results = inputs.results;
    let Which { step, element } = asked.crack;
    if !results.steps.iter().any(|known| known.step == step) {
        return Err(format!("This run has no step {step}."));
    }
    let (found, _) = cracks_in(results, solid, &asked.cracks, step, &|| results.go_on())?;
    let place = found
        .cracks
        .iter()
        .position(|crack| crack.element == element);
    let own = place.map(|place| {
        Arc::new(Chosen {
            members: found.members[place].clone(),
            crack: found.cracks[place].clone(),
        })
    });
    let own = own.ok_or_else(|| format!("There is no such crack in step {step}. Choose it again."));
    *last = Some((asked.cracks.clone(), asked.crack.clone(), own.clone()));
    own
}

/// The cracks of a step, the elements that are eroded or beyond the limit, and the eroded ones alone.
fn damage_in(
    inputs: &Inputs,
    solid: &Solid,
    asked: &Asked,
    step: u64,
    go_on: GoOn,
) -> Result<(Cracks, Vec<bool>, Vec<bool>), String> {
    let (results, rule) = (inputs.results, &asked.cracks);
    let (found, (amounts, gone)) = cracks_in(results, solid, rule, step, go_on)?;
    let limit = rule.limits().0;
    let marks = beyond(
        results,
        step,
        &rule.damage,
        amounts.as_deref(),
        limit,
        &gone,
    )?;
    Ok((found, marks, gone))
}

/// The directions and the outside of the part, or all that is missing.
fn frame_of(solid: &Solid, chosen: &Chosen, asked: &Asked) -> Result<Frame, Vec<String>> {
    let Some(growth) = asked.growth else {
        let along = chosen
            .crack
            .direction
            .map(|way| format!(" The crack goes along {} or the opposite.", shown(way)));
        return Err(vec![format!(
            "Say in which direction the crack grows, for the end that J is wanted for.{}",
            along.unwrap_or_default()
        )]);
    };
    let size = length(growth);
    if !(size > 0. && size.is_finite()) {
        return Err(vec!["The growth needs a number that is not zero.".into()]);
    }
    let frame =
        Frame::new(solid, &chosen.members, &chosen.crack, growth).map_err(|why| vec![why])?;
    let why = match (frame.plane.is_some(), asked.is_half) {
        (true, None) => {
            "The crack lies in a flat outer face of the part. Say whether this is a half model with the \
             crack in its plane of symmetry."
        }
        (true, Some(false)) => {
            "The crack lies in a flat outer face of the part. In a whole model there is material on both \
             sides of the crack, and J needs it."
        }
        (false, Some(true)) => {
            "There is material on both sides of the crack, so this is no half model with the crack in its \
             plane of symmetry."
        }
        _ => return Ok(frame),
    };
    Err(vec![why.into()])
}

fn check(asked: &Asked) -> Result<(), String> {
    asked.cracks.check()?;
    if !(LEAST_DISTANCES..=MOST_DISTANCES).contains(&asked.distances) {
        return Err(format!(
            "The number of distances must be from {LEAST_DISTANCES} to {MOST_DISTANCES}."
        ));
    }
    if asked
        .farthest
        .is_some_and(|far| !(far > 0. && far.is_finite()))
    {
        return Err("The largest distance must be a number above 0.".into());
    }
    Ok(())
}

/// What J was found to be in a step.
struct Found {
    /// Of the crack in this step. `None` when it closes on itself.
    length: Option<f64>,
    /// How far the crack reaches along its growth.
    reach: f64,
    /// Nothing where there is no room for J.
    circles: Option<Circles>,
    flux: Vec<Flux>,
    /// `None` when a sign speaks against it.
    j: Option<f64>,
    spread: f64,
    k: Option<f64>,
}

impl Found {
    fn inertia(&self) -> f64 {
        let size = mean(&self.flux, |one| one.j.abs());
        largest(&self.flux, |one| (one.inertia + one.kinetic).abs()) / size
    }
}

fn mean(all: &[Flux], of: impl Fn(&Flux) -> f64) -> f64 {
    all.iter().map(of).sum::<f64>() / all.len() as f64
}

fn largest(all: &[Flux], of: impl Fn(&Flux) -> f64) -> f64 {
    all.iter().map(of).fold(0., f64::max)
}

fn place_of(place: Vector) -> String {
    let [x, y, z] = place.map(|x| short(x) + 0.);
    format!("({x}, {y}, {z})")
}

fn percent(part: f64) -> String {
    format!("{:.1} %", 100. * part)
}

/// What is the same in all steps.
struct Far<'a> {
    inputs: &'a Inputs<'a>,
    solid: &'a Solid,
    asked: &'a Asked,
    chosen: Arc<Chosen>,
    frame: Frame,
    basis: Basis<'a>,
    loader: Loader<'a>,
    toughness: Toughness,
    regions: Option<Vec<i64>>,
    /// Those whose constants J takes, from the step in which the crack was chosen.
    home: BTreeSet<i64>,
    /// The largest length of the phase field that the case names in any region, or 0.
    around: f64,
    /// All that J was taken from in some step.
    entered: BTreeSet<i64>,
    /// The steps with numbers, their J, and in what they differ from the runs that J was compared with.
    differs: Vec<(u64, f64, Vec<compared::Other>)>,
    balance: Balance<'a>,
    doubts: Said,
    /// Why there is no J in a step.
    refused: Said,
    is_stopped: &'a (dyn Fn() -> bool + Sync),
    /// How far the crack reaches in the steps that were looked at.
    reaches: BTreeMap<u64, Option<f64>>,
}

impl Far<'_> {
    fn go_on(&self) -> Result<(), String> {
        match (self.is_stopped)() {
            true => Err("Stopped.".into()),
            false => self.inputs.results.go_on(),
        }
    }

    fn refuse(&mut self, step: u64, size: f64, why: &str) {
        self.refused.add(step, size, why);
    }

    /// The place in the list of the crack that has most elements of the chosen one, and how many have some.
    fn own_of(&self, cracks: &Cracks) -> Option<(usize, usize)> {
        let mut shared = vec![0; cracks.cracks.len()];
        for element in &self.chosen.members {
            if let Some(count) = shared.get_mut(cracks.crack_of[*element as usize] as usize) {
                *count += 1;
            }
        }
        let own = (0..shared.len()).max_by_key(|n| (shared[*n], usize::MAX - n));
        let pieces = shared.iter().filter(|count| **count > 0).count();
        own.filter(|n| shared[*n] > 0).map(|own| (own, pieces))
    }

    fn reach_at(&mut self, step: u64) -> Result<Option<f64>, String> {
        if let Some(known) = self.reaches.get(&step) {
            return Ok(*known);
        }
        let (cracks, ..) = damage_in(self.inputs, self.solid, self.asked, step, &|| self.go_on())?;
        let own = self.own_of(&cracks);
        let reach = own.map(|(own, _)| self.frame.tip(self.solid, &cracks.members[own]).far);
        self.reaches.insert(step, reach);
        Ok(reach)
    }

    /// The speed of the crack as a part of that of shear waves, from the steps around this one. They are taken
    /// so far apart that the size of an element does not matter much. `None` where the run does not show it.
    fn speed(&mut self, step: u64, size: f64) -> Result<Option<f64>, String> {
        let (Some(waves), Some(material)) = (self.basis.waves, self.basis.material) else {
            return Ok(None);
        };
        let steps = &self.inputs.results.steps;
        let Some(own) = steps.iter().position(|one| one.step == step) else {
            return Ok(None);
        };
        let mut speed = None;
        for wide in 1..steps.len() {
            let mut ends = [None; 2];
            let places = [own.saturating_sub(wide), (own + wide).min(steps.len() - 1)];
            for (end, first) in ends.iter_mut().zip(places) {
                // Before the crack was there it did not grow.
                let between: Vec<usize> = match first < own {
                    true => (first..=own).collect(),
                    false => (own..=first).rev().collect(),
                };
                for place in between {
                    if let Some(reach) = self.reach_at(steps[place].step)? {
                        *end = steps[place].time.map(|time| (time, reach));
                        break;
                    }
                }
            }
            let [Some(before), Some(after)] = ends else {
                break;
            };
            let time = after.0 - before.0;
            if time <= 0. {
                continue;
            }
            speed = Some(waves.part(&material, after.1 - before.1, time).max(0.));
            // The way that the second speed has in this time.
            let way = FAST[1] / waves.part(&material, 1., time);
            if way >= LEAST_WAY * size {
                break;
            }
        }
        Ok(speed)
    }

    /// `None` where the crack is not there.
    fn at_step(&mut self, step: u64) -> Result<Option<Found>, Problem> {
        let solid = self.solid;
        let found = damage_in(self.inputs, solid, self.asked, step, &|| self.go_on());
        let (cracks, marks, gone) = found.map_err(Problem::Step)?;
        let Some((own, pieces)) = self.own_of(&cracks) else {
            self.reaches.insert(step, None);
            self.refuse(step, 0., "The crack is not there, or it is too short.");
            return Ok(None);
        };
        if pieces > 1 {
            let text = format!(
                "The crack is still in {pieces} pieces. The one with the most elements counts."
            );
            self.doubts.add(step, pieces as f64, &text);
        }
        let reach = self.frame.tip(solid, &cracks.members[own]).far;
        self.reaches.insert(step, Some(reach));
        let length = cracks.cracks[own].length;
        let none = |reach| Found {
            length,
            reach,
            circles: None,
            flux: Vec::new(),
            j: None,
            spread: f64::NAN,
            k: None,
        };
        let home = |entered: &Entered| home_in_step(self.inputs, self.asked, &self.home, entered);
        let seen = Seen {
            cracks: &cracks,
            own,
            marks: &marks,
            gone: &gone,
            regions: self.regions.as_deref(),
            home: &home,
            farthest: self.asked.farthest,
            around: self.around,
        };
        let window = match Window::new(solid, &self.frame, &seen) {
            Ok(window) => window,
            Err(why) => {
                self.refuse(step, 0., &why);
                return Ok(Some(none(reach)));
            }
        };
        self.balance.look(step, "J").map_err(Problem::All)?;
        let fields = self
            .basis
            .read(self.inputs, &self.loader, &window.elements, step);
        let fields = fields.map_err(Problem::Step)?;
        let now = fields.step();
        let material = self.basis.material;
        let reader = Reader::new(&fields.body, &now, material.as_ref());
        let looks = look(&reader);
        if let Some(at) = looks.iter().position(|one| !one.is_number) {
            let why = format!(
                "Element {} near the crack has a value that is not a number.",
                window.elements[at]
            );
            self.refuse(step, 0., &why);
            return Ok(Some(none(reach)));
        }
        let has_lost: Vec<bool> = looks.iter().map(|one| one.has_lost).collect();
        let circles = match window.circles(solid, &has_lost, self.asked.distances) {
            Ok(circles) => circles,
            Err(why) => {
                self.refuse(step, 0., &why);
                return Ok(Some(none(reach)));
            }
        };
        let part = |(at, has_lost): (usize, &bool)| match window.is_damaged(at, *has_lost) {
            true => Part::Damaged,
            false => Part::Whole,
        };
        let parts: Vec<Part> = has_lost.iter().enumerate().map(part).collect();
        let velocity = fields.velocity.as_deref();
        let end = &window.tip.end;
        let mut flux = flux(&reader, velocity, end, &circles.all, &parts, &looks);
        let force = free_force(&reader, end, &circles.all, &parts, &mut flux);
        let speed = self.speed(step, window.tip.size).map_err(Problem::Step)?;
        let mut found = Found {
            circles: Some(circles),
            flux,
            ..none(reach)
        };
        let signs = Signs {
            over_length: self.over_length(&window),
            looks: &looks,
            parts: &parts,
            force,
            speed,
            is_mixed: self.asked.cracks.damage != Damage::Eroded
                && cracks.members[own].iter().any(|n| gone[*n as usize]),
        };
        self.judge(step, &mut found, &window, &reader, signs);
        self.entered.extend(&window.home);
        Ok(Some(found))
    }

    /// The length of the phase field, by the longest edge of the elements within it from the end of the crack. Each
    /// element is compared with the length of its own region, or with the smallest one that J is taken from where
    /// its region names none. The smallest ratio counts.
    fn over_length(&self, window: &Window) -> Option<f64> {
        let lengths = |regions: &BTreeSet<i64>| {
            let all = compared::lengths_of(self.inputs, regions, &self.asked.cracks.damage);
            all.into_iter().min_by(f64::total_cmp)
        };
        let least = lengths(&window.home)?;
        let mut parts: BTreeMap<Option<i64>, Vec<u32>> = BTreeMap::new();
        for element in &window.around_end {
            let region = self.regions.as_ref().map(|all| all[*element as usize]);
            parts.entry(region).or_default().push(*element);
        }
        let of_part = |(region, elements): (&Option<i64>, &Vec<u32>)| {
            let own = region.and_then(|region| lengths(&BTreeSet::from([region])));
            let length = own.unwrap_or(least);
            Some(length / edge_near(self.solid, elements, &window.tip, length)?)
        };
        let all = parts.iter().filter_map(of_part);
        // Where all are eroded, those of the crack say how large they were.
        Some(all.reduce(f64::min).unwrap_or(least / window.tip.size))
    }

    /// Looks for signs that J does not hold, and gives J where there is none.
    fn judge(
        &mut self,
        step: u64,
        found: &mut Found,
        window: &Window,
        reader: &Reader,
        signs: Signs,
    ) {
        let (looks, parts) = (signs.looks, signs.parts);
        let Some(circles) = found.circles.as_ref() else {
            return;
        };
        let flux = &found.flux;
        let (inner, outer) = (circles.all[0][0], circles.all[circles.all.len() - 1][1]);
        let j = mean(flux, |one| one.j);
        let size = mean(flux, |one| one.j.abs());
        let part = |x: f64| if size > 0. { x / size } else { 0. };
        let ends = flux.iter().map(|one| one.j);
        let ends = ends.fold([f64::MAX, f64::MIN], |[a, b], j| [a.min(j), b.max(j)]);
        found.spread = part(ends[1] - ends[0]);
        let mut against: Vec<(f64, String)> = Vec::new();
        let end = &window.tip.end;

        let flows = largest(flux, |one| f64::from(u8::from(one.is_plastic))) > 0.;
        let flows_inside = looks.iter().any(|one| one.is_plastic);
        if flows && reader.step.energy.is_none() {
            against.push((
                0.,
                "The material flows at the distances of J. J then needs the work of the stress at the \
                 integration points: the elastic energy is too small."
                    .into(),
            ));
        }
        if found.spread > MOST_SPREAD {
            against.push((
                found.spread,
                format!(
                    "J depends on the distance: the largest and the smallest differ by {}, and {} is allowed. \
                     Plastic flow, a load, inertia, or damage that is still growing beside the crack can be the \
                     reason.",
                    percent(found.spread),
                    percent(MOST_SPREAD)
                ),
            ));
        }
        let damaged = part(largest(flux, |one| one.damaged.abs()));
        let carries = "The damaged elements behind the end of the crack still carry load";
        if reader.step.energy.is_some() && damaged > DAMAGED[0] {
            against.push((
                damaged,
                format!(
                    "{carries}: they would change J by {}. The work density of the run also has what the damage has \
                     taken up, so J cannot have them.",
                    percent(damaged)
                ),
            ));
        } else if damaged > DAMAGED[1] {
            against.push((
                damaged,
                format!(
                    "{carries}: {} of J is in their stress and strain, and {} is allowed. The crack is not open there.",
                    percent(damaged),
                    percent(DAMAGED[1])
                ),
            ));
        } else if damaged > DAMAGED[0] {
            let text = format!(
                "{carries}: up to {} of J is in their stress and strain at one of the distances. J has this part.",
                percent(damaged)
            );
            self.doubts.add(step, damaged, &text);
        }
        match left_out(flux, size) {
            Ok(doubts) => {
                for (size, text) in &doubts {
                    self.doubts.add(step, *size, text);
                }
            }
            Err(refused) => against.push(refused),
        }
        let inertia = part(largest(flux, |one| one.inertia.abs()));
        if inertia > MOST_INERTIA {
            against.push((
                inertia,
                format!(
                    "Inertia is {} of J: what the mass within the circles adds. The elements next to the end are not in \
                     it, so J holds only in a body that hardly swings.",
                    percent(inertia)
                ),
            ));
        }
        self.judge_speed(step, signs.speed, &mut against);
        self.tell_width(step, window);
        let force = signs.force;
        let load = part(largest(flux, |one| one.load.abs()));
        if load > LOAD[0] {
            let text = format!(
                "Forces act on nodes within the circles, as a pressure on the faces of the crack does. J does not \
                 have them, and they would change it by {}.",
                percent(load)
            );
            match load > LOAD[1] {
                true => against.push((load, text)),
                false => self.doubts.add(step, load, &text),
            }
        }
        if force > FREE_FORCE[1] {
            against.push((
                force,
                format!(
                    "The forces on free nodes around the crack do not add up to zero: {} is left. A load, contact, \
                     or forces that the stress does not show act there, and J does not contain them.",
                    percent(force)
                ),
            ));
        } else if force > FREE_FORCE[0] {
            let text = format!(
                "The forces on free nodes around the crack do not add up to zero: {} is left. J does not \
                 contain a load there.",
                percent(force)
            );
            self.doubts.add(step, force, &text);
        }
        if end.symmetry.is_some() {
            let opening = opening(reader, window, outer);
            if opening > MOST_OPENING {
                against.push((
                    opening,
                    format!(
                        "The plane of the crack ahead of its end does not stay flat: it moves by {} of the \
                         largest displacement there. So it is no plane of symmetry.",
                        percent(opening)
                    ),
                ));
            }
        } else {
            let turn = window.turn.unwrap_or(MOST_TURN);
            let across = part(largest(flux, |one| one.across.abs()));
            let change = across * turn.abs().max(LEAST_TURN).sin();
            let [growth, normal, _] = end.axes;
            let own = plus_times(growth, turn.tan(), normal);
            let own = shown(super::body::times(1. / length(own), own));
            let turned = format!(
                "The elements of the crack go along {own}, which is {:.0} degrees from the growth that you gave",
                turn.abs().to_degrees()
            );
            if window.turn.is_none() {
                against.push((
                    0.,
                    "The crack behind its end is too short to see in which direction it goes."
                        .into(),
                ));
            } else if turn.abs() > MOST_TURN {
                against.push((
                    turn.abs(),
                    format!("{turned}. Give the direction at this end."),
                ));
            } else if change > MOST_CHANGE {
                against.push((
                    change,
                    format!(
                        "{turned}. The crack slides as well as opens, so a turn of {:.0} degrees changes J by {}. \
                         Give the exact direction, or take smaller elements.",
                        turn.abs().max(LEAST_TURN).to_degrees(),
                        percent(change)
                    ),
                ));
            } else if change > 0.2 * MOST_CHANGE {
                let text = format!(
                    "{turned}. The crack slides as well as opens, so a turn of {:.0} degrees changes J by {}.",
                    turn.abs().max(LEAST_TURN).to_degrees(),
                    percent(change)
                );
                self.doubts.add(step, change, &text);
            }
        }
        let loss = largest(flux, |one| one.loss);
        let strain = largest(flux, |one| one.strain);
        let is_large =
            !matches!(reader.step.stress, Kind::Small(_)) && strain > super::body::SMALL_STRAIN;
        if is_large && reader.step.energy.is_none() {
            self.doubts.add(step, strain, &limit_of_energy(strain));
        }
        if loss > MOST_LOSS && !flows {
            let text = format!(
                "The stress differs by {} from what the strain gives with E and Poisson's ratio. The material is \
                 damaged a little there, or the constants are wrong. With wrong constants K is wrong, and J is not.",
                percent(loss)
            );
            self.doubts.add(step, loss, &text);
        }
        if flows {
            self.doubts.add(
                step,
                0.,
                "The material flows at the distances of J. J then holds only while the load has grown in \
                 proportion everywhere, which is not so behind a crack that has grown. It counts the work of the \
                 flow like energy that could be given back.",
            );
        } else if flows_inside {
            let text = format!(
                "The material flows nearer to the end of the crack than {}, the smallest distance. J has the \
                 energy that goes into this flow too, not only that of the crack.",
                short(inner)
            );
            self.doubts.add(step, inner, &text);
        }
        for what in &circles.holds {
            let text = match *what == APART {
                true => format!(
                    "Within the smallest distance there is also {what}. J is that of the damaged zone as a whole, \
                     and there is no K."
                ),
                false => format!(
                    "Within the smallest distance there is also {what}. J is that of the crack and of this \
                     together, as if both moved on."
                ),
            };
            self.doubts.add(step, 0., &text);
        }
        let along = reader
            .material
            .and_then(|material| constraint(reader, material, end, parts));
        if let Some(material) = reader.material {
            let (is, other) = match material.is_plane_stress {
                true => ("plane stress", "plane strain"),
                false => ("plane strain", "plane stress"),
            };
            if along.is_some_and(|own| (own.part < 0.5) != material.is_plane_stress) {
                let text = format!(
                    "The stress along the front fits {other} better than {is}, which was chosen. K depends on it."
                );
                self.doubts.add(step, 0., &text);
            }
        }
        if against.is_empty() || self.asked.is_by_distance {
            let shown = compared::Shown {
                flows: flows_inside,
                is_half: end.symmetry.is_some(),
                apart: apart(reader, end, [inner, outer], parts),
                off_plane_strain: along.map(|own| own.off),
                is_wide: self.asked.cracks.damage == Damage::Eroded && !window.is_one_wide(),
                over_length: signs.over_length,
                is_mixed: signs.is_mixed,
                has_more: circles.holds.contains(APART),
            };
            let mut differs = shown.differs();
            if !against.is_empty() {
                differs.push(compared::Other {
                    words: "J does not hold in this step",
                    needs_load: false,
                });
            }
            self.differs.push((step, j, differs));
        }
        if against.is_empty() {
            found.j = Some(j);
            let gradient = looks.iter().map(|one| one.gradient).fold(0., f64::max);
            let is_small =
                matches!(reader.step.stress, Kind::Small(_)) || gradient < SMALL_GRADIENT;
            let is_fast = signs.speed.is_some_and(|speed| speed >= FAST[1]);
            let is_one = !circles.holds.contains(APART);
            let holds = !flows_inside && is_small && is_one && !is_fast && j >= 0.;
            let material = reader.material.filter(|_| holds);
            found.k = material.map(|material| (j * material.plane()).sqrt());
        }
        for (size, why) in against {
            self.refuse(step, size, &why);
        }
    }

    fn judge_speed(&mut self, step: u64, speed: Option<f64>, against: &mut Vec<(f64, String)>) {
        if self.basis.motion.is_none() {
            return;
        }
        let has_velocity = self.basis.velocity.is_some();
        let Some(speed) = speed else {
            if !has_velocity {
                self.doubts.add(
                    step,
                    0.,
                    "The run has no velocities, and Studio cannot see how fast the crack is. J of a crack that grows \
                     at 0.3, 0.4 and 0.5 of the speed of shear waves is then too high by 2, 4 and 8 %.",
                );
            }
            return;
        };
        let what = format!("The crack grows at {speed:.2} of the speed of shear waves");
        let times = "The times of the run are taken in the unit of time of its accelerations.";
        let too_high = percent(KINETIC[0] * speed.powi(2) + KINETIC[1] * speed.powi(4));
        if !has_velocity && speed >= FAST[1] {
            against.push((
                speed,
                format!(
                    "{what}. Without the velocities the kinetic energy is not known, and J would be too high by \
                     about {too_high}. {times}"
                ),
            ));
        } else if !has_velocity && speed >= FAST[0] {
            let text = format!(
                "Without the velocities the kinetic energy is not known. The crack grows at {speed:.2} of the speed of \
                 shear waves, so J is too high by about {too_high}. {times}"
            );
            self.doubts.add(step, speed, &text);
        }
        let Some(material) = self.basis.material.filter(|_| speed >= FAST[0]) else {
            return;
        };
        let text = match speed >= FAST[1] {
            true if speed > 1. => format!(
                "{what}. A crack that opens does not grow so fast: it has jumped, or a new crack ahead has joined it. So \
                 this is no speed of a crack, and there is no K. {times}"
            ),
            true => format!("{what}, so there is no K: J and K are related in another way then. {times}"),
            false => format!(
                "{what}. K is that of a crack at rest with this J, and too high by {} for this one. {times}",
                percent(release_of_speed(&material, speed).sqrt() - 1.)
            ),
        };
        self.doubts.add(step, speed, &text);
    }

    /// A crack of whole elements is a slot, whose J is above that of a sharp crack. The distances do not show it.
    fn tell_width(&mut self, step: u64, window: &Window) {
        let is_field = self.asked.cracks.damage != Damage::Eroded;
        if is_field && !self.toughness.words.is_empty() {
            // The width of the band is that of the phase field, and is in what the field takes up.
            self.doubts.add(
                step,
                0.,
                "The load sees a longer crack than the one that is found with a limit of a phase field: by about 1.5 \
                 times the length of the field in a run with a known toughness. So a formula for the specimen gives \
                 less than J with the size that is found.",
            );
            return;
        }
        let Some(wide) = window.wide else { return };
        // As it is shown.
        let part = (100. * wide / window.long).round() / 100.;
        if part < WIDE[0] {
            return;
        }
        let is_one = window.is_one_wide();
        let (low, high) = if is_one { (0.1, 0.1) } else { (0.2, 0.3) };
        let error = |x: f64| match x < 0.01 {
            true => format!("{:.1}", 100. * x),
            false => format!("{:.0}", 100. * x),
        };
        let range = |n: f64| match is_one {
            true => format!("{} %", error(high * n * part)),
            false => format!("{} to {} %", error(low * n * part), error(high * n * part)),
        };
        let start = match part < WIDE[1] {
            true => "The crack is a band",
            false => "Warning: J is too high for a sharp crack. The crack is a wide band",
        };
        let unit = self.inputs.length_unit();
        let unit = unit.map_or(String::new(), |unit| format!(" {unit}"));
        let text = format!(
            "{start}, w = {}{unit} across and a = {}{unit} long, w/a = {part:.2}. J of such a slot is above that of a \
             sharp crack by about {} for a short crack inside a large part, by {} for one from the edge over 0.4 of the \
             width, and by {} over 0.7 of it. J is not corrected. Take smaller elements, or fewer across the crack.",
            short(wide),
            short(window.long),
            range(1.1),
            range(3.2),
            range(9.)
        );
        self.doubts.add(step, part, &text);
    }

    /// Gc of the case in the unit of J, where it is one number and its unit is as well known as that of J.
    fn toughness(&self) -> Option<f64> {
        let units = &self.basis.units;
        let factor = match (units.are_known(), self.toughness.in_si) {
            (true, factor) => 1e-3 * factor?,
            (false, None) => 1.,
            (false, Some(_)) => return None,
        };
        self.toughness.value.map(|value| factor * value)
    }

    fn columns(&self, has_extension: bool) -> Vec<Column> {
        let units = &self.basis.units;
        let long = self.inputs.length_unit().map(str::to_string);
        let part = || Some(String::new());
        let mut all = vec![
            Column::new("J, mean of the distances", units.name("kJ/m²")).drawn(true),
            Column::new(SPREAD, part()),
        ];
        if self.toughness().is_some() {
            all.push(Column::new(GC, units.name("kJ/m²")).drawn(true));
        }
        if self.basis.material.is_some() {
            all.push(Column::new(K, units.name("MPa√m")));
        }
        if has_extension {
            let name = format!("extension along {}", self.way());
            all.push(Column::new(name, long.clone()));
        }
        all.push(Column::new(
            "smallest distance from the end of the crack",
            long.clone(),
        ));
        all.push(Column::new(
            "largest distance from the end of the crack",
            long,
        ));
        if self.basis.motion.is_some() {
            all.push(Column::new(
                "inertia and kinetic energy, as a part of J",
                part(),
            ));
        }
        all
    }

    fn row(&self, found: &Found, first: Option<f64>) -> Vec<f64> {
        let [j, k, _] = self.basis.factors;
        let number = |x: Option<f64>| x.unwrap_or(f64::NAN);
        let mut all = vec![number(found.j.map(|own| j * own)), found.spread];
        all.extend(self.toughness());
        if self.basis.material.is_some() {
            all.push(number(found.k.map(|own| k * own)));
        }
        all.extend(first.map(|first| found.reach - first));
        let circles = found.circles.as_ref();
        all.push(number(circles.map(|own| middle(own.all[0]))));
        all.push(number(
            circles.map(|own| middle(own.all[own.all.len() - 1])),
        ));
        if self.basis.motion.is_some() {
            all.push(found.inertia());
        }
        all
    }

    /// The growth as a followed crack has it, where it is along an axis.
    fn way(&self) -> String {
        let growth = self.frame.axes[0];
        let axis = (0..3).find(|axis| growth[*axis].abs() > 1. - 1e-9);
        match axis {
            Some(axis) => {
                let sign = if growth[axis] > 0. { "+" } else { "-" };
                format!("{sign}{}", ["x", "y", "z"][axis])
            }
            None => shown(growth),
        }
    }

    /// In what the run differs from those that J was compared with. Nothing when J is an estimate.
    fn differs(&self) -> Vec<String> {
        let basis = &self.basis;
        let of_run = compared::Afar {
            inputs: self.inputs,
            regions: &self.entered,
            measure: basis.stress.measure,
            points: basis.stress.points,
            has_own_energy: basis.energy.is_some(),
            is_plane_stress: basis.material.map(|own| own.is_plane_stress),
            is_half: self.frame.plane.is_some(),
            damage: &self.asked.cracks.damage,
        };
        let mut all: Vec<String> = of_run.differs().into_iter().map(String::from).collect();
        let most = self.differs.iter().map(|(_, j, _)| j.abs());
        let least = LEAST_J * most.fold(0., f64::max);
        let is_loaded = |j: &f64| j.abs() > least;
        let loaded = self.differs.iter().filter(|(_, j, _)| is_loaded(j)).count();
        let mut of_steps: Vec<(&compared::Other, Vec<u64>)> = Vec::new();
        for (step, j, others) in &self.differs {
            for own in others.iter().filter(|own| is_loaded(j) || !own.needs_load) {
                let mut known = of_steps.iter_mut();
                match known.find(|(known, _)| known.words == own.words) {
                    Some((_, steps)) => steps.push(*step),
                    None => of_steps.push((own, vec![*step])),
                }
            }
        }
        if loaded == 0 {
            all.push("it has no load".into());
        }
        all.extend(of_steps.into_iter().map(|(own, steps)| {
            let all = if own.needs_load {
                loaded
            } else {
                self.differs.len()
            };
            match steps.len() == all {
                true => own.words.into(),
                false => format!("{} (in {})", own.words, listed(&steps)),
            }
        }));
        all
    }

    fn explain(&self, series: &mut Series) {
        let basis = &self.basis;
        let mut notes = Notes::default();
        let differs = self.differs();
        series.explain(compared::from_afar(&differs));
        // A crack that grows unsteadily, and the width of a slot, are not seen. So it is never better.
        let least = match differs.is_empty() {
            true => Status::Estimate,
            false => Status::Trial,
        };
        series.explain(MEANING);
        let what = "forces at nodes, and with them J,";
        let status = self.balance.tell(what, series, &mut notes).max(least);
        let count = self.balance.count();
        for text in self.doubts.sentences(count) {
            series.explain(text);
        }
        for text in self.refused.sentences(usize::MAX) {
            series.explain(format!("There is no J. {text}"));
        }
        if basis.material.is_none() {
            series.explain(
                "Without the constants of an elastic material nobody can see which elements around the crack are \
                 damaged below your limit. J holds only when there are none at its distances.",
            );
        }
        basis.explain(self.inputs, series, &mut notes);
        if basis.material.is_some() {
            notes.add(
                "K is √(J E'), with E' of plane strain or plane stress. It follows from J alone and holds for a \
                 linear elastic body, and the parts of modes I, II and III are not known. Where the crack also tears \
                 out of the plane (mode III), this is the K of no mode, because that part has 2G in place of E'.",
            );
        }
        if basis.energy.is_none() {
            notes.add("The energy is half of stress times strain, as in an elastic material.");
        }
        if basis.motion.is_some() {
            notes.add(
                match basis.velocity.is_some() {
                    true => "Inertia and the kinetic energy are included, also for a crack that grows.",
                    false => {
                        "Inertia is included. The kinetic energy is not, because the run names no velocities. J holds \
                         for a crack that is slow against the waves in the material."
                    }
                },
            );
        }
        if basis.motion.is_some() {
            notes.add(
                "The inertia and the kinetic energy of damaged elements are left out of J. The nodes of broken elements ring, \
                 and their accelerations are large and say nothing about the body.",
            );
        }
        if !self.toughness.words.is_empty() {
            notes.add(format!(
                "The case names {}, for each new area in the units of the run. That is an input and not computed. The \
                 solution of a mesh takes up more than Gc: with elements of size h and the length l of the phase field \
                 about 1 + h/(2 l) times Gc for AT2 and 1 + 3 h/(8 l) times for AT1. J is another one while the crack \
                 does not yet move on steadily.",
                self.toughness.words
            ));
        }
        let [low, high] = self.frame.ends;
        let unit = self
            .inputs
            .length_unit()
            .map_or(String::new(), |unit| format!(" {unit}"));
        notes.add(format!(
            "The crack is the one with element {} in step {}. It grows along {}, and J is the mean over the \
             thickness of {}{unit} along {}.",
            self.asked.crack.element,
            self.asked.crack.step,
            self.way(),
            short(high - low),
            shown(self.frame.axes[2])
        ));
        if self.frame.plane.is_some() {
            notes.add("The mesh is one half of the body. J is that of the whole one.");
        }
        notes.add(
            "Each distance is the middle between two circles around the end of the crack. Where all distances agree, J is \
             their mean.",
        );
        notes.add(match basis.energy.is_some() {
            true => "Damaged elements between the circles are left out, and eroded ones too.",
            false => {
                "Damaged elements between the circles count with half of their own stress times strain. So J has the load \
                 that a band of damage still carries. This holds where the band behind the end stays as it is while \
                 the crack moves on. Eroded elements are left out."
            }
        });
        notes.add(
            "Distances that agree do not show the error of the mesh. A crack of eroded elements counts as a slot, \
             whose J lies above that of a sharp crack.",
        );
        notes.add(
            "Thermal and initial strain, body forces, and a pressure on the faces of the crack are not taken into \
             account.",
        );
        basis.units.note("J and K", &mut notes);
        series.add_notes(notes);
        for column in &mut series.columns {
            column.status = Some(status);
        }
    }

    fn title(&self) -> String {
        let Which { step, element } = &self.asked.crack;
        format!("J of the crack with element {element} in step {step}, from afar")
    }
}

fn middle([inner, outer]: [f64; 2]) -> f64 {
    0.5 * (inner + outer)
}

/// J times E' by the square of K for a crack that opens and grows at a part of the speed of shear waves. After
/// L. B. Freund, Dynamic Fracture Mechanics, 1990.
pub(super) fn release_of_speed(material: &Material, speed: f64) -> f64 {
    let kappa = material.kappa();
    // Of the two waves, squared: shear by pressure.
    let slower = (kappa - 1.) / (kappa + 1.);
    let square = speed * speed;
    let (along, across) = ((1. - slower * square).sqrt(), (1. - square).sqrt());
    let rayleigh = 4. * along * across - (1. + across * across).powi(2);
    // 4 / (kappa + 1) is 1 / (1 - nu) in plane strain, and 1 + nu in plane stress.
    square * along * 4. / ((kappa + 1.) * rayleigh)
}

/// J does not have the inertia and the kinetic energy of damaged elements. This is right while they hold little of the
/// mass: what they seem to add then comes from nodes that ring. Gives the doubts, or why there is no J, each with its
/// size. `size` is that of J.
pub(super) fn left_out(flux: &[Flux], size: f64) -> Result<Vec<(f64, String)>, (f64, String)> {
    let seen = (flux.iter()).filter(|one| one.left_out.abs() > LEFT_OUT * size);
    let seen = seen.map(|one| [one.left_out.abs() / size, one.mass]);
    let Some([most, mass]) = seen.reduce(|a, b| [a[0].max(b[0]), a[1].max(b[1])]) else {
        return Ok(Vec::new());
    };
    let what = format!(
        "J leaves out the inertia and the kinetic energy of the damaged elements, which are {} of J at one of the \
         distances.",
        percent(most)
    );
    let held = format!(
        "The damaged elements hold {} of the mass within the circles, and nobody can tell their ringing from their \
         motion with the body.",
        percent(mass)
    );
    if mass > DAMAGED_MASS[1] {
        let allowed = percent(DAMAGED_MASS[1]);
        let why = format!("{what} {held} {allowed} is allowed.");
        return Err((mass, why));
    }
    let ring = "The nodes of broken elements ring, which says nothing about the body.";
    let mut doubts = vec![(most, format!("{what} {ring}"))];
    // In a sentence of its own, because sentences with the same beginning are said once for all steps.
    if mass >= DAMAGED_MASS[0] {
        let more = "J leaves out both. Without this motion J is too high: by up to 5 % for a crack that runs steadily at up \
            to half of the speed of shear waves.";
        doubts.push((mass, format!("{held} {more}")));
    }
    Ok(doubts)
}

/// What was seen beside the fields around the crack.
struct Signs<'a> {
    looks: &'a [Look],
    parts: &'a [Part],
    /// Left on free nodes.
    force: f64,
    speed: Option<f64>,
    /// See [`compared::Shown`].
    over_length: Option<f64>,
    /// Some elements of a crack that was found with a field are eroded.
    is_mixed: bool,
}

/// What the case says about the energy that the phase field takes up.
struct Toughness {
    /// `None` when there are several.
    value: Option<f64>,
    words: String,
    /// How much of J/m² its unit is, where that is known.
    in_si: Option<f64>,
}

impl Toughness {
    fn new(inputs: &Inputs, regions: &BTreeSet<i64>) -> Self {
        let mut words = Vec::new();
        let mut values = Vec::new();
        for region in regions {
            for own in inputs.toughness(*region) {
                let model = own.model.as_ref().map(|name| format!(", {name}"));
                words.push(format!(
                    "Gc = {} for the phase field {:?}{} in {}",
                    own.value,
                    own.field,
                    model.unwrap_or_default(),
                    inputs.name_of(*region)
                ));
                values.push(own.value);
            }
        }
        values.dedup();
        let unit = inputs.unit_of_table(units::Kind::Release);
        Self {
            value: values.first().copied().filter(|_| values.len() == 1),
            words: words.join(", "),
            in_si: unit.and_then(|unit| units::in_si(units::Kind::Release, unit)),
        }
    }
}

const LEFT_OUT_NAME: &str = "inertia and kinetic energy of the damaged elements, not in J";
const GC: &str = "Gc of the case, not computed";
const SPREAD: &str = "dependence on the distance: largest less smallest J, as a part of J";
const K: &str = "K derived from J, not split into modes";
const MEANING: &str = "J is the energy that flows from the material around into the end of the crack, for each new \
    area. It is the energy release of the crack only when the material at the distances of J is elastic and the \
    damaged zone moves on without a change. All that the damaged zone takes up is in it.";

/// How much the plane of symmetry ahead of the crack bends, as a part of the displacements around.
fn opening(reader: &Reader, window: &Window, reach: f64) -> f64 {
    let end = &window.tip.end;
    let normal = cross(end.axes[2], end.axes[0]);
    let near = 1e-3 * reach;
    let (mut sum, mut all) = ([0.; 3], Vec::new());
    let mut ahead = [f64::MAX, f64::MIN];
    let mut nodes: Vec<u32> = (reader.body.groups.iter())
        .flat_map(|group| group.nodes.iter().copied())
        .collect();
    nodes.sort_unstable();
    nodes.dedup();
    for node in nodes {
        let moved = reader.step.displacement[node as usize];
        let [x, y] = end.seen(reader.body.places[node as usize]);
        sum = plus_times(sum, 1., moved);
        all.push(moved);
        if x > near && y.abs() < near && x < reach {
            let own = dot(moved, normal);
            ahead = [ahead[0].min(own), ahead[1].max(own)];
        }
    }
    let mean = super::body::times(1. / all.len() as f64, sum);
    let most = all.iter().map(|moved| length(minus(*moved, mean)));
    let most = most.fold(0., f64::max);
    match most > 0. {
        true => (ahead[1] - ahead[0]).max(0.) / most,
        false => 0.,
    }
}

/// The laws have nothing but elastic constants that J needs, and these are known.
fn has_constants(inputs: &Inputs, regions: &BTreeSet<i64>) -> bool {
    let is_elastic = |region: &i64| {
        matches!(
            inputs.law(*region),
            Some(Law::Elastic | Law::ElasticWithDamage)
        )
    };
    regions.iter().all(is_elastic) && inputs.elastic_where_whole(regions).is_ok()
}

/// Both are known to have one material, and J reads them in the same way: with the same constants, and from the same
/// fields. Constants that nobody knows are not the same, and equal ones of a metal do not say when it flows.
fn are_alike(inputs: &Inputs, asked: &Asked, one: &BTreeSet<i64>, other: &BTreeSet<i64>) -> bool {
    if one == other {
        return true;
    }
    let all: BTreeSet<i64> = one.union(other).copied().collect();
    if !inputs.are_of_one(&all) && !has_constants(inputs, &all) {
        return false;
    }
    let of = |regions: &BTreeSet<i64>| {
        let basis = Basis::new(inputs, regions, asked.is_plane_stress, Stiffness::Compared);
        let basis = basis.ok()?;
        let constants = basis.material.map(|own| (own.young, own.poisson));
        Some((constants, [basis.energy.is_some(), basis.plastic.is_some()]))
    };
    let (Some((own, reads)), Some((others, also))) = (of(one), of(other)) else {
        return false;
    };
    let is_same = match (own, others) {
        (Some(own), Some(others)) => are_equal(own, others),
        _ => own == others,
    };
    is_same && reads == also
}

/// Adds the regions that the crack goes through and that are of the same material.
fn with_alike(
    inputs: &Inputs,
    asked: &Asked,
    mut home: BTreeSet<i64>,
    through: &BTreeSet<i64>,
) -> BTreeSet<i64> {
    for region in through
        .iter()
        .filter(|region| !home.contains(region))
        .copied()
        .collect::<Vec<_>>()
    {
        let mut more = home.clone();
        more.insert(region);
        if are_alike(inputs, asked, &home, &more) {
            home = more;
        }
    }
    home
}

/// The regions that J may be taken from in a step: those at the end of the crack and those that it has gone through by
/// then. `home` are those of the step in which the crack was chosen. They say only which material it must be, so a
/// step does not depend on that choice.
fn home_in_step(
    inputs: &Inputs,
    asked: &Asked,
    home: &BTreeSet<i64>,
    entered: &Entered,
) -> Result<BTreeSet<i64>, String> {
    if entered.at_end.is_empty() {
        return Ok(home.clone());
    }
    let both: BTreeSet<i64> = home.union(&entered.at_end).copied().collect();
    if are_alike(inputs, asked, home, &both) {
        let now = entered.at_end.clone();
        return Ok(with_alike(inputs, asked, now, &entered.through));
    }
    let new: BTreeSet<i64> = both.difference(home).copied().collect();
    let new = numbers_of(&new);
    let where_to = match has_constants(inputs, &both) {
        true => format!("another material, that of region {new}"),
        false => format!("region {new}, and nobody says that its material is the same"),
    };
    // With a field the whole crack counts, and it then lies in both.
    let choose = match asked.cracks.damage {
        Damage::Eroded => " Choose it in this step.",
        Damage::Value { .. } => "",
    };
    Err(format!(
        "The crack has grown into {where_to}. J has the constants of the place where the crack was chosen.{choose}"
    ))
}

fn numbers_of(regions: &BTreeSet<i64>) -> String {
    let all: Vec<String> = regions.iter().map(i64::to_string).collect();
    all.join(", ")
}

/// The regions at the end of the crack in the step in which it was chosen, whose constants J needs.
fn home_of(
    inputs: &Inputs,
    solid: &Solid,
    asked: &Asked,
    own: &Chosen,
    loader: &Loader,
) -> Result<BTreeSet<i64>, String> {
    let regions = loader.region_of_each()?;
    // Without a growth nobody knows which end counts.
    let (Some(regions), Ok(frame)) = (regions, frame_of(solid, own, asked)) else {
        return loader.regions(Some(&own.members));
    };
    let gone = gone_by(inputs.results, solid, asked.crack.step)?;
    let gone = gone.unwrap_or_else(|| vec![false; solid.count]);
    let tip = frame.tip(solid, &own.members);
    Ok(entered(solid, &tip, &own.members, &gone, &regions).at_end)
}

/// Why these regions at the end of the crack leave no J. Constants that differ are found where they are read.
fn no_one_material(inputs: &Inputs, home: &BTreeSet<i64>) -> Option<String> {
    let is_one = home.len() < 2 || inputs.are_of_one(home) || has_constants(inputs, home);
    (!is_one).then(|| {
        format!(
            "The end of the crack lies in regions {}, and nobody says that they are of one material. J needs one.",
            numbers_of(home)
        )
    })
}

pub(crate) fn before(inputs: &Inputs, asked: &Asked) -> Result<Before, String> {
    let loader = Loader::new(inputs.results, inputs.mesh, &|| false);
    let solid = inputs.run.solid()?;
    let mut missing = Missing::default();
    let mut found = Vec::new();
    if let Err(why) = check(asked) {
        missing.j.add(why);
    }
    let own = match missing.j.0.is_empty() {
        true => chosen(inputs, &solid, asked),
        false => Err(String::new()),
    };
    let home = match &own {
        Ok(own) => home_of(inputs, &solid, asked, own, &loader)?,
        Err(_) => loader.regions(None)?,
    };
    let basis = Basis::new(inputs, &home, asked.is_plane_stress, Stiffness::Compared);
    match own {
        Err(why) if why.is_empty() => {}
        Err(why) => missing.j.add(why),
        Ok(own) => match frame_of(&solid, &own, asked) {
            Err(all) => all.into_iter().for_each(|why| missing.j.add(why)),
            Ok(frame) => {
                // Without a basis its own reasons say what is missing.
                let why = basis
                    .as_ref()
                    .ok()
                    .and_then(|_| no_one_material(inputs, &home));
                why.into_iter().for_each(|why| missing.j.add(why));
                let step = asked.crack.step;
                let regions = loader.region_of_each()?;
                let go_on = &|| inputs.results.go_on();
                let (cracks, marks, gone) = damage_in(inputs, &solid, asked, step, go_on)?;
                let place = cracks
                    .cracks
                    .iter()
                    .position(|crack| crack.element == asked.crack.element);
                let seen = Seen {
                    cracks: &cracks,
                    own: place
                        .ok_or("The files of this run have changed. Choose the crack again.")?,
                    marks: &marks,
                    gone: &gone,
                    regions: regions.as_deref(),
                    home: &|entered: &Entered| home_in_step(inputs, asked, &home, entered),
                    farthest: asked.farthest,
                    around: 0.,
                };
                match Window::new(&solid, &frame, &seen) {
                    Err(why) => found.push(format!("There is no J in step {step}. {why}")),
                    Ok(window) => {
                        let unit = inputs
                            .length_unit()
                            .map_or(String::new(), |unit| format!(" {unit}"));
                        found.push(format!(
                            "In step {step} the crack ends at {}, and J can be taken up to {}{unit} from there.",
                            place_of(window.tip.end.place),
                            short(window.limit())
                        ));
                        let bytes = inputs.results.steps.iter().map(|step| {
                            bytes_of(inputs, basis.as_ref().ok(), window.elements.len(), step)
                        });
                        let bytes = bytes.max().unwrap_or(0);
                        found.push(effort(inputs, window.elements.len(), "up to there", bytes));
                    }
                }
            }
        },
    }
    let no_k = match basis {
        Ok(basis) => basis.no_k,
        Err(more) => {
            more.j.0.into_iter().for_each(|why| missing.j.add(why));
            more.k.0.into_iter().next()
        }
    };
    let k = no_k.filter(|_| missing.j.0.is_empty()).map(|why| Possible {
        key: "k",
        name: "K derived from J",
        missing: vec![why],
    });
    let j = Possible {
        key: "j",
        name: "J",
        missing: missing.j.0,
    };
    Ok(Before {
        analyses: std::iter::once(j).chain(k).collect(),
        found,
        regions: home,
    })
}

pub(crate) fn size(inputs: &Inputs, asked: &Asked, steps: &[&Step]) -> Result<u64, String> {
    let loader = Loader::new(inputs.results, inputs.mesh, &|| false);
    let solid = inputs.run.solid()?;
    let own = chosen(inputs, &solid, asked)?;
    let regions = home_of(inputs, &solid, asked, &own, &loader)?;
    let basis = Basis::new(inputs, &regions, asked.is_plane_stress, Stiffness::Compared);
    // Nobody knows yet how many elements are near enough, so all count.
    let all = inputs.mesh.element_count();
    let bytes = |step: &&Step| bytes_of(inputs, basis.as_ref().ok(), all, step);
    Ok(steps.iter().map(bytes).sum())
}

pub(crate) fn series(
    inputs: &Inputs,
    asked: &Asked,
    steps: &[&Step],
    job: &Job,
) -> Result<Series, String> {
    check(asked)?;
    if asked.is_by_distance && steps.len() != 1 {
        return Err("J against the distance is that of one step. Choose one.".into());
    }
    let solid = inputs.run.solid()?;
    let own = chosen(inputs, &solid, asked)?;
    let frame = frame_of(&solid, &own, asked).map_err(|all| all.join(" "))?;
    let loader = Loader::new(inputs.results, inputs.mesh, job.is_stopped);
    let regions = home_of(inputs, &solid, asked, &own, &loader)?;
    let basis = Basis::new(inputs, &regions, asked.is_plane_stress, Stiffness::Compared)
        .map_err(|all| all.j.0.join(" "))?;
    if let Some(why) = no_one_material(inputs, &regions) {
        return Err(why);
    }
    let mut far = Far {
        inputs,
        solid: &solid,
        asked,
        chosen: own,
        frame,
        basis,
        toughness: Toughness::new(inputs, &regions),
        regions: loader.region_of_each()?,
        around: compared::lengths_of(inputs, &loader.regions(None)?, &asked.cracks.damage)
            .into_iter()
            .fold(0., f64::max),
        entered: BTreeSet::new(),
        home: regions,
        differs: Vec::new(),
        loader,
        balance: Balance::new(inputs, job)?,
        doubts: Said::default(),
        refused: Said::default(),
        is_stopped: job.is_stopped,
        reaches: BTreeMap::new(),
    };
    let mut fields = far.basis.fields();
    if let Damage::Value { field, .. } = &asked.cracks.damage {
        fields.push(field);
    }
    if asked.is_by_distance {
        return by_distance(far, steps[0], &fields, job);
    }
    // The extension counts from the first step of the crack, so none may be left out.
    let has_extension = steps.len() == inputs.results.steps.len();
    let mut series = Series::new(far.title(), far.columns(has_extension));
    let known = complete(inputs.results, steps, &fields, &mut series)?;
    let (mut first, mut values) = (None, Vec::new());
    let of_step = |step: &Step| {
        if !known.contains(&step.step) {
            return Ok(Some(Vec::new()));
        }
        let Some(found) = far.at_step(step.step)? else {
            return Ok(Some(Vec::new()));
        };
        let first = *first.get_or_insert((step.step, found.reach, found.length));
        values.extend(found.j.map(|j| (step.step, j)));
        Ok(Some(far.row(&found, has_extension.then_some(first.1))))
    };
    let mut series = over_some(
        inputs.results,
        steps,
        series,
        job.is_stopped,
        job.tell,
        of_step,
    )?;
    if values.is_empty() && !(job.is_stopped)() {
        let why: Vec<String> = far.refused.sentences(usize::MAX).collect();
        return Err(format!(
            "There is no J in any of these steps. {}",
            why.join(" ")
        ));
    }
    far.explain(&mut series);
    if let Some((step, _, length)) = first.filter(|_| has_extension) {
        let unit = far
            .inputs
            .length_unit()
            .map_or(String::new(), |unit| format!(" {unit}"));
        let already = length.map_or(String::new(), |length| {
            format!(
                " The crack was {}{unit} long there already, which the extension does not have.",
                short(length)
            )
        });
        series.note(format!(
            "The extension is how much farther the crack reaches along {} than in step {step}, the first in which \
             it was long enough.{already} It is that of the farthest place of the front. A growth across this direction \
             does not count.",
            far.way()
        ));
    }
    let most = values.iter().fold(0_f64, |most, (_, j)| most.max(j.abs()));
    let below = values.iter().filter(|(_, j)| *j < -ROUNDING * most);
    let below: Vec<u64> = below.map(|(step, _)| *step).collect();
    if !below.is_empty() {
        series.explain(negative(&super::job::listed(&below)));
    }
    Ok(series.finish())
}

/// J at each distance in one step.
fn by_distance(mut far: Far, step: &Step, fields: &[&str], job: &Job) -> Result<Series, String> {
    let long = far.inputs.length_unit().map(str::to_string);
    let [j, k, _] = far.basis.factors;
    let [of_j, of_k] = ["kJ/m²", "MPa√m"].map(|unit| far.basis.units.name(unit));
    let mut columns = vec![
        Column::new("distance from the end of the crack", long),
        Column::new("J", of_j.clone()).drawn(true),
        Column::new(
            match far.basis.energy.is_some() {
                true => "J that the stress and strain of the damaged elements would add",
                false => "part of J from the stress and strain of the damaged elements",
            },
            of_j.clone(),
        ),
        Column::new("part of J from inertia and kinetic energy", of_j.clone()),
    ];
    let is_dynamic = far.basis.motion.is_some();
    if is_dynamic {
        columns.push(Column::new(LEFT_OUT_NAME, of_j.clone()));
    }
    let title = format!(
        "{}, against the distance in step {}",
        far.title(),
        step.step
    );
    let mut series = Series::new(title, columns);
    complete(far.inputs.results, &[step], fields, &mut series)?;
    (job.tell)(Progress::Start {
        columns: series.columns.clone(),
        steps: 1,
    });
    let found = far.at_step(step.step).map_err(|problem| match problem {
        Problem::Step(why) | Problem::All(why) => why,
    })?;
    let circles = found.as_ref().and_then(|found| found.circles.clone());
    let (Some(found), Some(circles)) = (found, circles) else {
        return Err(far.refused.sentences(1).collect::<Vec<_>>().join(" "));
    };
    series.across = Some(0);
    for (circle, own) in circles.all.iter().zip(&found.flux) {
        let mut values = vec![
            middle(*circle),
            j * own.j,
            j * own.damaged,
            j * (own.inertia + own.kinetic),
        ];
        values.extend(is_dynamic.then_some(j * own.left_out));
        series.rows.push(Row {
            step: None,
            time: None,
            values: (values.into_iter())
                .map(|x| Some(x + 0.).filter(|x| x.is_finite()))
                .collect(),
        });
    }
    series.singles = vec![Single {
        name: "J".into(),
        unit: of_j.unwrap_or_default(),
        value: found.j.map(|own| j * own),
    }];
    if let Some(value) = far.toughness() {
        series.singles.push(Single {
            name: GC.into(),
            unit: far.basis.units.name("kJ/m²").unwrap_or_default(),
            value: Some(value),
        });
    }
    if far.basis.material.is_some() {
        series.singles.push(Single {
            name: K.into(),
            unit: of_k.unwrap_or_default(),
            value: found.k.map(|own| k * own),
        });
    }
    let own = "Studio's own rule, without which there is no J";
    let holds = found.spread <= MOST_SPREAD;
    series.checks.push(Checked {
        rule: own.into(),
        holds,
        text: format!(
            "J may change by {} over the distances. It changes by {}.",
            percent(MOST_SPREAD),
            percent(found.spread)
        ),
    });
    for why in far
        .refused
        .sentences(1)
        .filter(|why| !why.starts_with("J depends"))
    {
        series.checks.push(Checked {
            rule: own.into(),
            holds: false,
            text: why,
        });
    }
    if let Some(time) = step.time {
        series.note(format!("The step has the time {time}."));
    }
    let last = circles.all[circles.all.len() - 1][1];
    series.note(format!(
        "There is no distance beyond {}, because {}.",
        short(last),
        circles.limit
    ));
    far.explain(&mut series);
    if found.j.is_some_and(|j| j < 0.) {
        series.explain(negative("this step"));
    }
    Ok(series.finish())
}
