//! J of cracks without sharp faces, in plates that are solved here.

use super::*;
use crate::analysis::fracture::far::Flux;

const E: f64 = 200e3;
const NU: f64 = 0.3;
/// Edge of the elements, in mm.
const H: f64 = 0.05;
/// Across the plate, one element of the crack in the middle.
const NX: usize = 20;
const NY: usize = 31;
const J: &str = "J, mean of the distances";
const K: &str = "K derived from J, not split into modes";
const SPREAD: &str = "dependence on the distance: largest less smallest J, as a part of J";
const EXTENSION: &str = "extension along +x";

/// A plate in plane strain and tension, one element thick, with a part of its stiffness in each element.
struct Plate {
    nx: usize,
    ny: usize,
    /// Length of the elements of each column along x, by that along y.
    widths: Vec<f64>,
    stiffness: Vec<f64>,
    /// Half of the work of the loads, for each mm of the thickness.
    energy: f64,
    /// Of the nodes, counted along x first.
    moved: Vec<[f64; 2]>,
}

fn slopes(x: f64, y: f64, stretch: f64) -> [[f64; 2]; 4] {
    [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].map(|[a, b]| {
        [
            a * (1. + b * y) * 0.5 / (H * stretch),
            b * (1. + a * x) * 0.5 / H,
        ]
    })
}

fn stress_of(e: [[f64; 2]; 2]) -> [f64; 4] {
    let lame = E * NU / (1. + NU) / (1. - 2. * NU);
    let shear = 0.5 * E / (1. + NU);
    let even = lame * (e[0][0] + e[1][1]);
    [
        even + 2. * shear * e[0][0],
        even + 2. * shear * e[1][1],
        even,
        shear * (e[0][1] + e[1][0]),
    ]
}

impl Plate {
    /// `loads` are forces at places, besides the tension in MPa at both ends. In a half model the lower
    /// side is held where it has stiffness.
    fn solve(
        ny: usize,
        is_half: bool,
        tension: f64,
        loads: &[(usize, usize, f64)],
        stiffness: impl Fn(usize, usize) -> f64,
    ) -> Self {
        Self::swing([NX, ny], is_half, tension, loads, 0., stiffness)
    }

    /// A whole plate with so many elements along x and y.
    fn wide(counts: [usize; 2], stiffness: impl Fn(usize, usize) -> f64) -> Self {
        Self::swing(counts, false, 100., &[], 0., stiffness)
    }

    /// The same with loads that swing. `mass` is the density times the square of the angular frequency.
    fn swing(
        counts: [usize; 2],
        is_half: bool,
        tension: f64,
        loads: &[(usize, usize, f64)],
        mass: f64,
        stiffness: impl Fn(usize, usize) -> f64,
    ) -> Self {
        let widths = vec![1.; counts[0]];
        Self::of(
            (widths, counts[1]),
            is_half,
            tension,
            loads,
            mass,
            stiffness,
        )
    }

    /// With elements that are longer along x than across.
    fn stretched(
        counts: [usize; 2],
        stretch: f64,
        stiffness: impl Fn(usize, usize) -> f64,
    ) -> Self {
        Self::graded((vec![stretch; counts[0]], counts[1]), stiffness)
    }

    /// With columns of elements of different lengths along x.
    fn graded(columns: (Vec<f64>, usize), stiffness: impl Fn(usize, usize) -> f64) -> Self {
        Self::of(columns, false, 100., &[], 0., stiffness)
    }

    fn of(
        (widths, ny): (Vec<f64>, usize),
        is_half: bool,
        tension: f64,
        loads: &[(usize, usize, f64)],
        mass: f64,
        stiffness: impl Fn(usize, usize) -> f64,
    ) -> Self {
        let nx = widths.len();
        let elements = (0..nx * ny).map(|n| (n % nx, n / nx));
        let stiffness: Vec<f64> = elements.map(|(i, j)| stiffness(i, j)).collect();
        let node = |i: usize, j: usize| j * (nx + 1) + i;
        let count = 2 * (nx + 1) * (ny + 1);
        let band = 2 * (nx + 3);
        // The lower half, row by row, the diagonal last.
        let mut matrix = vec![0.; count * (band + 1)];
        let at = |row: usize, column: usize| row * (band + 1) + band + column - row;
        let gauss = (1. / 3_f64).sqrt();
        for (number, part) in stiffness.iter().enumerate() {
            let (i, j) = (number % nx, number / nx);
            let stretch = widths[i];
            let nodes = [
                node(i, j),
                node(i + 1, j),
                node(i + 1, j + 1),
                node(i, j + 1),
            ];
            for (x, y) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)] {
                let slopes = slopes(gauss * x, gauss * y, stretch);
                for (b, own) in slopes.iter().enumerate() {
                    for way in 0..2 {
                        let mut strain = [[0.; 2]; 2];
                        for k in 0..2 {
                            strain[way][k] += 0.5 * own[k];
                            strain[k][way] += 0.5 * own[k];
                        }
                        let [xx, yy, _, xy] = stress_of(strain);
                        let column = 2 * nodes[b] + way;
                        for (a, slope) in slopes.iter().enumerate() {
                            let force =
                                [xx * slope[0] + xy * slope[1], xy * slope[0] + yy * slope[1]];
                            for (k, force) in force.into_iter().enumerate() {
                                let row = 2 * nodes[a] + k;
                                let shape = |n: usize| {
                                    let [p, q] = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]][n];
                                    0.25 * (1. + gauss * x * p) * (1. + gauss * y * q)
                                };
                                let own = if k == way {
                                    mass * shape(a) * shape(b)
                                } else {
                                    0.
                                };
                                if row >= column {
                                    matrix[at(row, column)] +=
                                        part * 0.25 * H * H * stretch * (force - own);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut force = vec![0.; count];
        for i in 0..=nx {
            let beside = widths[i.saturating_sub(1)..(i + 1).min(nx)].iter();
            let share = 0.5 * beside.sum::<f64>();
            force[2 * node(i, ny) + 1] += share * H * tension;
            if !is_half {
                force[2 * node(i, 0) + 1] -= share * H * tension;
            }
        }
        for (i, j, load) in loads {
            force[2 * node(*i, *j) + 1] += load;
        }
        let loads_of = force.clone();
        let mut held = vec![2 * node(nx, 0)];
        match is_half {
            true => held.extend(
                (0..nx)
                    .filter(|i| stiffness[*i] > 0.)
                    .map(|i| 2 * node(i + 1, 0) + 1),
            ),
            false => held.extend([2 * node(nx, ny), 2 * node(nx, ny / 2) + 1]),
        }
        if is_half {
            held.extend(
                (0..nx)
                    .filter(|i| stiffness[*i] > 0.)
                    .map(|i| 2 * node(i, 0) + 1),
            );
        }
        held.extend((0..count).filter(|n| matrix[at(*n, *n)] == 0.));
        for n in held {
            matrix[at(n, n)] += 1e15;
        }
        // L D Lᵀ, which also holds for loads that swing faster than the plate by itself.
        let mut pivot = vec![0.; count];
        for row in 0..count {
            let first = row.saturating_sub(band);
            for column in first..=row {
                let start = first.max(column.saturating_sub(band));
                let sum: f64 = (start..column)
                    .map(|k| matrix[at(row, k)] * pivot[k] * matrix[at(column, k)])
                    .sum();
                let left = matrix[at(row, column)] - sum;
                match row == column {
                    true => pivot[row] = left,
                    false => matrix[at(row, column)] = left / pivot[column],
                }
            }
        }
        for row in 0..count {
            let first = row.saturating_sub(band);
            let sum: f64 = (first..row).map(|k| matrix[at(row, k)] * force[k]).sum();
            force[row] -= sum;
        }
        for row in (0..count).rev() {
            let last = (row + band + 1).min(count);
            let sum: f64 = (row + 1..last).map(|k| matrix[at(k, row)] * force[k]).sum();
            force[row] = force[row] / pivot[row] - sum;
        }
        let ends = loads_of.iter().zip(&force);
        Self {
            nx,
            ny,
            widths,
            stiffness,
            energy: 0.5 * ends.map(|(load, moved)| load * moved).sum::<f64>(),
            moved: force.chunks(2).map(|u| [u[0], u[1]]).collect(),
        }
    }

    /// The place of a line of nodes.
    fn line(&self, i: usize) -> f64 {
        H * self.widths[..i].iter().sum::<f64>()
    }

    /// The column that a place lies in, with its first line. A place on a line belongs to the column behind it.
    fn column(&self, x: f64) -> (usize, f64) {
        let lines = (0..self.nx).map(|i| (i, self.line(i)));
        lines
            .take_while(|(_, line)| *line < x + 1e-6 * H)
            .last()
            .unwrap()
    }

    fn block(&self) -> Block {
        let size = [self.nx as f64, H * self.ny as f64, H];
        let lines: Vec<f64> = (0..=self.nx).map(|i| self.line(i)).collect();
        Block::new(12, [self.nx, self.ny, 1], size)
            .moved(|[x, y, z]| [lines[x.round() as usize], y, z])
    }

    fn add_to(&self, run: &mut Run, block: &Block) {
        let node = |x: f64| (x / H).round() as usize;
        let moved = |[x, y, _]: Vector| {
            let (i, line) = self.column(x);
            let i = i + usize::from(x > line + 0.5 * H * self.widths[i]);
            let [u, v] = self.moved[node(y) * (self.nx + 1) + i];
            [u, v, 0.]
        };
        run.step()
            .field("displacement", "mm", block.at_nodes(moved))
            .field(
                "stress",
                "MPa",
                block.at_points(8, |place| self.stress(place)),
            );
    }

    fn stress(&self, [x, y, _]: Vector) -> Vec<f64> {
        let (i, line) = self.column(x);
        let j = (y / H).floor() as usize;
        let local = |x: f64| 2. * x / H - 1.;
        let stretch = self.widths[i];
        let corner = j * (self.nx + 1) + i;
        let nodes = [
            corner,
            corner + 1,
            corner + self.nx + 2,
            corner + self.nx + 1,
        ];
        let mut strain = [[0.; 2]; 2];
        for (slope, node) in slopes(
            local((x - line) / stretch),
            local(y - H * j as f64),
            stretch,
        )
        .iter()
        .zip(nodes)
        {
            for (row, u) in strain.iter_mut().zip(self.moved[node]) {
                (0..2).for_each(|k| row[k] += slope[k] * u);
            }
        }
        let part = self.stiffness[j * self.nx + i];
        let [xx, yy, zz, xy] = stress_of(strain).map(|x| part * x);
        vec![xx, yy, zz, xy, 0., 0.]
    }

    fn eroded(&self) -> Vec<bool> {
        self.stiffness.iter().map(|part| *part == 0.).collect()
    }
}

fn material(law: &str) -> Value {
    json!([{"law": law, "youngs_modulus": 200, "modulus_unit": "GPa", "poissons_ratio": NU,
        "density": 7850, "density_unit": "kg/m^3"}])
}

/// The plates as steps of one run, with their eroded elements.
fn run_of(plates: &[Plate]) -> Run {
    let block = plates[0].block();
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = material("elastic");
    for plate in plates {
        plate.add_to(&mut run, &block);
        run.erode(plate.eroded());
    }
    run
}

/// A crack in a row of a plate, from the side x = 0 over some elements.
fn slit_at(row: usize, long: usize) -> impl Fn(usize, usize) -> f64 {
    move |i, j| f64::from(u8::from(j != row || i >= long))
}

/// The crack in the middle row, from the side x = 0 over some elements.
fn slit(long: usize) -> impl Fn(usize, usize) -> f64 {
    move |i, j| f64::from(u8::from(j != NY / 2 || i >= long))
}

fn cracked(long: usize) -> Plate {
    Plate::solve(NY, false, 100., &[], slit(long))
}

/// J of a sharp edge crack in a long plate, in kJ/m². H. Tada, The Stress Analysis of Cracks Handbook.
fn handbook(crack: f64) -> f64 {
    let (x, half) = (crack, 0.5 * std::f64::consts::PI * crack);
    let shape = 0.752 + 2.02 * x + 0.37 * (1. - half.sin()).powi(3);
    let shape = shape * (half.tan() / half).sqrt() / half.cos();
    let k = 100. * (std::f64::consts::PI * crack).sqrt() * shape;
    k * k * (1. - NU * NU) / E
}

fn about(element: usize) -> Value {
    json!({"analysis": {"kind": "far_crack", "cracks": {"damage": "eroded", "least": 3},
        "crack": {"step": 0, "element": element}, "growth": [1, 0, 0], "is_plane_stress": false,
        "distances": 4}})
}

const FIRST: usize = NX * (NY / 2);

fn with(mut question: Value, key: &str, value: Value) -> Value {
    question["analysis"][key] = value;
    question
}

fn numbers(table: &Series, name: &str) -> Vec<f64> {
    let place = table.columns.iter().position(|column| column.name == name);
    let place = place.unwrap_or_else(|| panic!("no column {name}: {:?}", table.columns));
    let rows = table.rows.iter();
    rows.map(|row| row.values[place].unwrap_or(f64::NAN))
        .collect()
}

fn missing(facts: &Facts) -> String {
    let all = facts.analyses.iter().flat_map(|one| &one.missing);
    all.cloned().collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn refused(run: &Run, question: Value, words: &str) {
    let why = run.ask(question).unwrap_err();
    assert!(why.contains(words), "{why}");
}

#[test]
fn a_crack_of_eroded_elements_has_the_j_of_the_handbook() {
    let run = run_of(&[8, 9, 10].map(cracked));
    let table = run.ask(about(FIRST)).unwrap();
    let j = numbers(&table, J);
    for (own, long) in j.iter().zip([8., 9., 10.]) {
        let part = own / handbook(H * long);
        // The slot counts as a little longer than the crack, and the plate is not long.
        assert!((1.02..1.06).contains(&part), "{part}");
    }
    assert!(numbers(&table, SPREAD).iter().all(|part| *part < 0.005));
    near(&numbers(&table, EXTENSION), &[0., H, 2. * H], 1e-5);
    let plane = E / (1. - NU * NU);
    let k: Vec<f64> = j.iter().map(|j| (j * plane / 1000.).sqrt()).collect();
    near(&numbers(&table, K), &k, 1e-9);
    assert_eq!(table.columns[0].unit.as_deref(), Some("kJ/m²"));
    assert_eq!(table.status, Status::Estimate);
    let reasons = table.reasons.join(" ");
    for words in [
        "This J is an estimate. In 12 solver runs",
        "damaged zone moves on",
        "Checked: nodes",
    ] {
        assert!(reasons.contains(words), "{words}: {reasons}");
    }

    // The same crack, chosen in a later step, and a part of the steps without an extension.
    let mut question = about(FIRST);
    question["analysis"]["crack"]["step"] = 2.into();
    question["steps"] = json!([1]);
    let one = run.ask(question).unwrap();
    near(&numbers(&one, J), &j[1..2], 1e-12);
    assert!(one.columns.iter().all(|column| column.name != EXTENSION));
}

#[test]
fn j_against_the_distance_is_a_table_of_its_own() {
    let run = run_of(&[8, 9].map(cracked));
    let question = with(about(FIRST), "is_by_distance", true.into());
    refused(&run, question.clone(), "one step");
    let mut question = question;
    question["steps"] = json!([1]);
    let table = run.ask(question.clone()).unwrap();
    assert_eq!((table.across, table.rows.len()), (Some(0), 4));
    let far = numbers(&table, "distance from the end of the crack");
    assert!(far.windows(2).all(|two| two[1] > two[0] + H));
    let j = numbers(&table, "J");
    let mean = j.iter().sum::<f64>() / 4.;
    near(&[table.singles[0].value.unwrap()], &[mean], 1e-12);
    assert!(table.checks.iter().all(|check| check.holds));
    assert!(
        table.says("a side of the part, lowest x"),
        "{:?}",
        table.notes
    );
    // The user can stay nearer to the crack.
    let near = with(question.clone(), "farthest", 0.385.into());
    let near = run.ask(near).unwrap();
    assert!(numbers(&near, "distance from the end of the crack")[2] < 0.35);
    assert!(near.says("you want none farther out"));
    let near = with(question, "farthest", 0.2.into());
    refused(&run, near, "no room for J");
}

#[test]
fn what_is_not_said_or_does_not_fit_is_named() {
    let mut run = run_of(&[cracked(8)]);
    let ask =
        |run: &Run, key: &str, value: Value| missing(&run.facts(with(about(FIRST), key, value)));
    assert_eq!(missing(&run.facts(about(FIRST))), "");
    let found = run.facts(about(FIRST)).found.join(" ");
    assert!(found.contains("up to 0.4008 mm from there"), "{found}");
    assert!(ask(&run, "growth", Value::Null).contains("Say in which direction"));
    assert!(ask(&run, "growth", json!([0, 0, 0])).contains("not zero"));
    assert!(ask(&run, "growth", json!([0, 1, 0])).contains("out of the mean plane"));
    assert!(ask(&run, "is_plane_stress", Value::Null).contains("plane strain"));
    assert!(ask(&run, "is_half", true.into()).contains("no half model"));
    assert!(ask(&run, "distances", 2.into()).contains("from 3 to 50"));
    assert!(ask(&run, "crack", json!({"step": 0, "element": 1})).contains("no such crack"));
    assert!(ask(&run, "crack", json!({"step": 7, "element": 1})).contains("no step 7"));
    // The end at the side of the part, and a direction that the crack does not have.
    refused(
        &run,
        with(about(FIRST), "growth", json!([-1, 0, 0])),
        "no room",
    );
    let turned = json!([0.95, 0.3, 0]);
    refused(
        &run,
        with(about(FIRST), "growth", turned),
        "degrees from the growth",
    );

    run.index["mesh"]["materials"] = Value::Null;
    let facts = run.facts(about(FIRST));
    assert!(facts.analyses[0].missing[0].contains("material"));
    let law = facts.asks.iter().find(|ask| ask.label == "Law").unwrap();
    assert!(law
        .choices
        .iter()
        .any(|[value, _]| value == "elastic_with_damage"));
    let mut question = about(FIRST);
    question["given"] = json!({"materials": [{"law": "elastic_with_damage"}]});
    let facts = run.facts(question);
    assert!(facts
        .asks
        .iter()
        .any(|ask| ask.label == "Young's modulus" && ask.is_needed));
}

#[test]
fn a_half_model_has_the_j_of_the_whole_one() {
    // One element across the crack here is two in the whole plate.
    let half = Plate::solve(16, true, 100., &[], |i, j| {
        f64::from(u8::from(j > 0 || i >= 8))
    });
    let whole = Plate::solve(32, false, 100., &[], |i, j| {
        f64::from(u8::from(!(15..17).contains(&j) || i >= 8))
    });
    let run = run_of(&[half]);
    assert!(missing(&run.facts(about(0))).contains("half model"));
    let is_half = |is: bool| with(about(0), "is_half", is.into());
    assert!(missing(&run.facts(is_half(false))).contains("both sides"));
    let own = run.ask(is_half(true)).unwrap();
    let other = run_of(&[whole]).ask(about(15 * NX)).unwrap();
    near(&numbers(&own, J), &numbers(&other, J), 1e-6);

    // Ahead of the crack the plane must stay where it is.
    let bent = Plate::solve(16, false, 100., &[], |i, j| {
        f64::from(u8::from(j > 0 || i >= 8))
    });
    refused(&run_of(&[bent]), is_half(true), "no plane of symmetry");
}

/// The crack is a band whose elements keep some of their stiffness.
fn banded(long: usize, rest: f64, beside: f64) -> Plate {
    Plate::solve(NY, false, 100., &[], |i, j| match j.abs_diff(NY / 2) {
        0 if i < long => rest,
        1 if i <= long => beside,
        _ => 1.,
    })
}

fn band(rest: f64, beside: f64) -> Run {
    band_of(&banded(10, rest, beside))
}

fn band_of(plate: &Plate) -> Run {
    let block = plate.block();
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = material("elastic_with_damage");
    plate.add_to(&mut run, &block);
    let step = &mut run.index["steps"][0]["fields"];
    step["damage"] = step["stress"].clone();
    let damage = plate
        .stiffness
        .iter()
        .flat_map(|part| [1. - part; 8])
        .collect();
    let mut field = run.floats("damage", &[plate.nx * plate.ny, 8], damage);
    field["at"] = "point".into();
    run.index["steps"][0]["fields"]["damage"] = field;
    run
}

fn plate_block() -> Block {
    Block::new(12, [NX, NY, 1], [H * NX as f64, H * NY as f64, H])
}

fn of_band() -> Value {
    let damage = json!({"value": {"field": "damage", "reduce": {"component": 0}, "is_above": true,
        "limit": 0.9, "points": "mean"}});
    with(
        about(FIRST),
        "cracks",
        json!({"damage": damage, "least": 3}),
    )
}

#[test]
fn a_band_of_damage_counts_only_when_it_is_open() {
    let eroded = numbers(&run_of(&[cracked(10)]).ask(about(FIRST)).unwrap(), J);
    let run = band(1e-7, 1.);
    let table = run.ask(of_band()).unwrap();
    near(&numbers(&table, J), &eroded, 1e-3);
    let why = band(1e-2, 1.).ask(of_band()).unwrap_err();
    assert!(
        why.contains("still carry load") && why.contains("10.0 % is allowed"),
        "{why}"
    );

    // The work that a damaged material has taken up is not what it stores.
    let mut worked = band(1e-7, 1.);
    let work = plate_block().at_points(8, |[x, ..]| vec![1. + x]);
    worked.field("work_density", "MPa", work);
    near(&numbers(&worked.ask(of_band()).unwrap(), J), &eroded, 1e-3);

    // The same without a word about the damage in the law.
    let mut silent = band(1e-7, 1.);
    silent.index["mesh"]["materials"] = material("elastic");
    near(&numbers(&silent.ask(of_band()).unwrap(), J), &eroded, 1e-3);

    // Elements below the limit that have lost stiffness are found by their stress. They stay out of the
    // distances ahead of the crack.
    let far = "smallest distance from the end of the crack";
    let softer = band(1e-7, 0.5).ask(of_band()).unwrap();
    assert!(numbers(&softer, J)[0] > eroded[0]);
    assert!(numbers(&softer, far)[0] >= numbers(&table, far)[0]);

    // For forces and energies this law stays one whose stress does not give the energy.
    let question = json!({"analysis": {"kind": "energies"}});
    let facts = run.facts(question);
    let elastic = facts
        .analyses
        .iter()
        .find(|one| one.key == "elastic_energy");
    assert!(elastic.unwrap().missing[0].contains("has damage"));
}

/// The energy that the plate stores, at a fixed load, grows by J for each new area.
#[test]
fn the_load_that_a_band_of_damage_carries_belongs_to_j() {
    // J summed over two elements of growth, by the energy for the same growth.
    let part = |rest: f64| {
        let plates = [9, 10, 11].map(|long| banded(long, rest, 1.));
        let j = |plate: &Plate| numbers(&band_of(plate).ask(of_band()).unwrap(), J)[0];
        let sum = H / 3. * (j(&plates[0]) + 4. * j(&plates[1]) + j(&plates[2]));
        sum / (plates[2].energy - plates[0].energy)
    };
    // The energy of elements is no smooth function of the size, in the same way for each stiffness.
    let open = part(0.);
    let question = with(of_band(), "is_by_distance", true.into());
    for rest in [1e-4, 5e-4, 1e-3] {
        let run = band(rest, 1.);
        let table = run.ask(of_band()).unwrap();
        near(&[part(rest)], &[open], 3e-3);
        assert!(numbers(&table, SPREAD)[0] < 0.003);
        let part = numbers(
            &run.ask(question.clone()).unwrap(),
            "part of J from the stress and strain of the damaged elements",
        );
        let most = part.iter().fold(0_f64, |most, x| most.max(x.abs())) / numbers(&table, J)[0];
        assert_eq!(table.says("J has this part"), most > 0.02, "{rest}: {most}");
    }

    // A work density also has what the damage has taken up.
    let mut run = band(1e-2, 1.);
    run.index["mesh"]["materials"] = material("von_mises");
    let work = plate_block().at_points(8, |[x, ..]| vec![1. + x]);
    run.field("work_density", "MPa", work);
    let flow = plate_block().at_points(8, |_| vec![0.]);
    run.field("equivalent_plastic_strain", "", flow);
    refused(&run, of_band(), "so J cannot have them");
}

/// A phase field in the words of the solvers of NumerixWeave: constants and Gc by region, and no unit.
#[test]
fn the_toughness_of_the_case_stands_beside_j() {
    let wanted = numbers(&band(1e-7, 1.).ask(of_band()).unwrap(), J);
    let mut run = band(1e-7, 1.);
    let work = plate_block().at_points(8, |[x, ..]| vec![1. + x]);
    run.field("work_density", "MPa", work);
    let region = |id: i32, gc: f64| {
        json!({"id": id, "name": "plate", "kind": "elastic", "model": "Elastic", "E": 200e3, "nu": NU,
            "density": 7.85e-9, "damage": {"phi": {"model": "AT2", "length": 3. * H, "Gc": gc}}})
    };
    run.regions(vec![1; NX * NY], Value::Null);
    run.index["regions"] = json!([region(1, 2.7)]);
    run.index["mesh"]["length_unit"] = Value::Null;
    for field in run.index["steps"][0]["fields"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        field["unit"] = Value::Null;
    }
    let mut question = of_band();
    let labels =
        |facts: &Facts| -> Vec<String> { facts.asks.iter().map(|ask| ask.label.clone()).collect() };
    let facts = run.facts(question.clone());
    assert_eq!(
        labels(&facts),
        ["Units of the run", "Order of the integration points"]
    );
    assert_eq!(missing(&facts), "");
    let gc = "Gc of the case, not computed";
    // All in the units of the run, which has the numbers of mm and MPa.
    let table = run.ask(question.clone()).unwrap();
    near(&numbers(&table, J), &wanted, 1e-6);
    near(&numbers(&table, gc), &[2.7], 1e-12);
    question["given"] = json!({"units": "mm, t, s"});
    let table = run.ask(question.clone()).unwrap();
    near(&numbers(&table, J), &wanted, 1e-6);
    near(&numbers(&table, gc), &[2.7], 1e-12);
    assert_eq!(table.columns[2].unit.as_deref(), Some("kJ/m²"));
    assert_eq!(table.status, Status::Trial);
    assert!(table.says("Gc = 2.7 for the phase field \"phi\", AT2 in region 1 \"plate\""));
    // The width of a phase field makes no slot.
    assert!(table.says("The load sees a longer crack") && !table.says("w/a"));
    let text = table.csv();
    assert!(
        text.contains("The crack was 0.5 mm long there already"),
        "{text}"
    );
    let single = run
        .ask(with(question.clone(), "is_by_distance", true.into()))
        .unwrap()
        .singles;
    assert_eq!((&*single[1].name, single[1].value), (gc, Some(2.7)));

    // Two materials around the crack: both are named, and none is drawn as the one.
    let halves = (0..NX * NY).map(|n| 1 + i32::from(n % NX >= 5));
    run.regions(halves.collect(), Value::Null);
    run.index["regions"] = json!([region(1, 2.7), region(2, 3.)]);
    let table = run.ask(question).unwrap();
    assert!(table.columns.iter().all(|column| column.name != gc));
    assert!(table.says("Gc = 3 for the phase field"));
}

#[test]
fn a_load_or_another_crack_near_the_end_leaves_no_j() {
    let loads = [(4, NY / 2 + 1, 5.), (4, NY / 2, -5.)];
    let wedge = Plate::solve(NY, false, 0., &loads, slit(10));
    refused(&run_of(&[wedge]), about(FIRST), "do not add up to zero");

    let two = Plate::solve(NY, false, 100., &[], |i, j| match j {
        15 | 19 => f64::from(u8::from(i >= 8)),
        _ => 1.,
    });
    refused(&run_of(&[two]), about(FIRST), "another crack");

    let branched = Plate::solve(NY, false, 100., &[], |i, j| match (j, i) {
        (15, 0..10) | (16..19, 5) => 0.,
        _ => 1.,
    });
    refused(&run_of(&[branched]), about(FIRST), "bend or a branch");
}

#[test]
fn a_crack_that_ends_within_the_thickness_has_no_j() {
    let block = Block::new(12, [NX, NY, 2], [1., 1.55, 0.1]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = material("elastic");
    let eroded = (0..2 * NX * NY).map(|n| n / NX == NY / 2 && n % NX < 8);
    run.step()
        .field("displacement", "m", block.at_nodes(|_| [0.; 3]))
        .field("stress", "Pa", block.at_points(8, |_| vec![0.; 6]))
        .erode(eroded.collect());
    let facts = run.facts(about(FIRST));
    assert!(missing(&facts).contains("does not go through the thickness"));
}

#[test]
fn a_notch_of_the_mesh_goes_on_as_the_crack() {
    let plate = cracked(10);
    let whole = numbers(&run_of(&[cracked(10)]).ask(about(FIRST)).unwrap(), J);
    let is_notch = |n: usize| n / NX == NY / 2 && n % NX < 5;
    let mut block = plate.block();
    let kept = |n: &usize| !is_notch(*n);
    block.elements = (0..NX * NY)
        .filter(kept)
        .map(|n| block.elements[n].clone())
        .collect();
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = material("elastic");
    plate.add_to(&mut run, &block);
    run.erode(
        (0..NX * NY)
            .filter(kept)
            .map(|n| plate.stiffness[n] == 0.)
            .collect(),
    );
    // The crack begins where the notch ends.
    let table = run.ask(about(FIRST)).unwrap();
    near(&numbers(&table, J), &whole, 0.005);
    let reasons = table.reasons.join(" ");
    assert!(reasons.contains("the end of a notch"), "{reasons}");
}

#[test]
fn a_row_that_is_eroded_along_a_slit_counts_as_the_crack() {
    let plate = cracked(10);
    let whole = numbers(&run_of(&[cracked(10)]).ask(about(FIRST)).unwrap(), J);
    // The eroded elements have nodes of their own on the lower side, but for the front of the slit.
    let mut block = plate.block();
    let low = H * (NY / 2) as f64;
    let mut twins: HashMap<u32, u32> = HashMap::new();
    for nodes in &mut block.elements[FIRST..FIRST + 10] {
        for node in nodes {
            let [x, y, z] = block.places[*node as usize];
            if (y - low).abs() < 1e-9 && x < 9.5 * H {
                let new = block.places.len() as u32;
                *node = *twins.entry(*node).or_insert(new);
                if *node == new {
                    block.places.push([x, y, z]);
                }
            }
        }
    }
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = material("elastic");
    plate.add_to(&mut run, &block);
    run.erode(plate.eroded());
    near(&numbers(&run.ask(about(FIRST)).unwrap(), J), &whole, 1e-6);
}

#[test]
fn another_region_ends_the_distances() {
    let mut run = run_of(&[cracked(8)]);
    let regions = (0..NX * NY).map(|n| if n % NX < 15 { 1 } else { 2 });
    let mut materials = json!([material("elastic")[0], material("elastic")[0]]);
    materials[0]["region"] = 1.into();
    materials[1]["region"] = 2.into();
    run.regions(regions.collect(), materials);
    let found = run.facts(about(FIRST)).found.join(" ");
    assert!(found.contains("up to 0.35"), "{found}");
    refused(&run, about(FIRST), "region 2 begins there");
    let shorter = with(about(FIRST), "distances", 3.into());
    refused(&run, shorter, "no room");
}

/// A turn of the whole body changes neither the energy nor J, but the strain is no longer that of small
/// displacements.
#[test]
fn a_body_that_has_turned_keeps_its_j() {
    let plate = cracked(8);
    let block = plate.block();
    let still = run_of(&[cracked(8)]);
    let j = numbers(&still.ask(about(FIRST)).unwrap(), J);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = material("elastic");
    let (sin, cos) = 0.5_f64.sin_cos();
    let node = |x: f64| (x / H).round() as usize;
    let turned = |[x, y, _]: Vector| {
        let [u, v] = plate.moved[node(y) * (NX + 1) + node(x)];
        [
            cos * (x + u) - sin * (y + v) - x,
            sin * (x + u) + cos * (y + v) - y,
            0.,
        ]
    };
    plate.add_to(&mut run, &block);
    let file = run.folder.path().join("stress-0");
    let bytes = std::fs::read(&file).unwrap();
    let all: Vec<f64> = (bytes.chunks_exact(8))
        .map(|x| f64::from_le_bytes(x.try_into().unwrap()))
        .collect();
    let stress = all.chunks_exact(6).flat_map(|row| {
        let [xx, yy, zz, xy] = [row[0], row[1], row[2], row[3]];
        [
            cos * cos * xx + sin * sin * yy - 2. * sin * cos * xy,
            sin * sin * xx + cos * cos * yy + 2. * sin * cos * xy,
            zz,
            sin * cos * (xx - yy) + (cos * cos - sin * sin) * xy,
            0.,
            0.,
        ]
    });
    run.field("stress", "MPa", stress.collect())
        .field("displacement", "mm", block.at_nodes(turned))
        .erode(plate.eroded())
        .change("stress", "measure", "Cauchy".into());
    let table = run.ask(about(FIRST)).unwrap();
    near(&numbers(&table, J), &j, 0.005);
    assert!(numbers(&table, K)[0].is_nan());
}

#[test]
fn flow_and_inertia_are_said_or_refused() {
    let plate = cracked(8);
    let block = plate.block();
    let mut run = run_of(&[cracked(8)]);
    let j = numbers(&run.ask(about(FIRST)).unwrap(), J);
    run.index["mesh"]["materials"] = material("von_mises");
    let flow = |reach: f64| {
        block.at_points(8, move |[x, y, _]| {
            let far = (x - 0.4).hypot(y - 0.5 * H * NY as f64);
            vec![if far < reach { 0.01 } else { 0. }]
        })
    };
    run.field("equivalent_plastic_strain", "", flow(0.));
    near(&numbers(&run.ask(about(FIRST)).unwrap(), J), &j, 1e-12);
    // Within the smallest distance the flow takes a part of J, and there is no K.
    run.field("equivalent_plastic_strain", "", flow(0.06));
    let table = run.ask(about(FIRST)).unwrap();
    near(&numbers(&table, J), &j, 1e-12);
    assert!(numbers(&table, K)[0].is_nan());
    assert!(table
        .reasons
        .iter()
        .any(|why| why.contains("goes into this flow")));
    // Farther out J needs the work of the stress, and says what it is then.
    run.field("equivalent_plastic_strain", "", flow(0.3));
    refused(&run, about(FIRST), "needs the work of the stress");

    let swinging = |mass: f64| {
        let plate = Plate::swing([NX, NY], false, 100., &[], mass, slit(8));
        let node = |x: f64| (x / H).round() as usize;
        // The density is 7.85e-9 t/mm³.
        let pushed = block.at_nodes(|[x, y, _]| {
            let [u, v] = plate.moved[node(y) * (NX + 1) + node(x)];
            [u, v, 0.].map(|u| -mass / 7.85e-9 * u)
        });
        let mut run = run_of(&[plate]);
        run.index["analysis"] = "dynamic".into();
        run.field("acceleration", "mm/s^2", pushed);
        run
    };
    let table = swinging(1e4).ask(about(FIRST)).unwrap();
    let part = numbers(&table, "inertia and kinetic energy, as a part of J")[0];
    assert!((0.01..0.1).contains(&part), "{part}");
    // With inertia J stays the same at all distances.
    assert!(numbers(&table, SPREAD)[0] < 0.1 * part);
    assert!(table.says("kinetic energy"));
    refused(&swinging(1.2e5), about(FIRST), "Inertia is");
}

/// A plate whose crack is eroded, and whose hole is not in the mesh.
fn with_hole(plate: &Plate, is_hole: impl Fn(usize, usize) -> bool) -> Run {
    let mut block = plate.block();
    let kept = |n: &usize| !is_hole(n % plate.nx, n / plate.nx);
    let all: Vec<usize> = (0..plate.nx * plate.ny).filter(kept).collect();
    block.elements = all.iter().map(|n| block.elements[*n].clone()).collect();
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = material("elastic");
    plate.add_to(&mut run, &block);
    run.erode(all.iter().map(|n| plate.stiffness[*n] == 0.).collect());
    run
}

#[test]
fn a_hole_near_the_end_is_not_taken_into_the_circles() {
    // 24 elements of crack, and a hole of 3 by 2 elements.
    let (counts, row) = ([40, 41], 20);
    for (from, up) in [(20, 3), (26, 1)] {
        let is_hole = |i: usize, j: usize| {
            (from..from + 3).contains(&i) && (row + up..row + up + 2).contains(&j)
        };
        let plate = Plate::wide(counts, |i, j| {
            f64::from(u8::from(!is_hole(i, j) && (j != row || i >= 24)))
        });
        refused(
            &with_hole(&plate, is_hole),
            about(row * 40),
            "hole 1, is there",
        );
    }
}

#[test]
fn eroded_spots_ahead_leave_j_but_no_k() {
    let plate = Plate::wide([40, 41], |i, j| match (j, i) {
        (20, 0..24) | (21, 26) => 0.,
        _ => 1.,
    });
    let table = run_of(&[plate]).ask(about(20 * 40)).unwrap();
    assert!(numbers(&table, J)[0] > 0.);
    assert!(numbers(&table, K)[0].is_nan());
    let reasons = table.reasons.join(" ");
    assert!(reasons.contains("the damaged zone as a whole"), "{reasons}");
}

#[test]
fn the_width_of_the_band_is_said_beside_the_table() {
    let said = |long: usize| {
        let table = run_of(&[cracked(long)]).ask(about(FIRST)).unwrap();
        table.reasons.join(" ")
    };
    let reasons = said(8);
    for words in [
        "Warning: J is too high",
        "w = 0.05 mm across and a = 0.4008 mm",
        "w/a = 0.12",
        "by 4 % for one from",
    ] {
        assert!(reasons.contains(words), "{words}: {reasons}");
    }
    let reasons = said(12);
    assert!(reasons.contains("The crack is a band, w = 0.05 mm") && !reasons.contains("Warning"));
}

#[test]
fn a_pressure_on_the_faces_is_said_or_refused() {
    let pressed = |pressure: f64| {
        let loads: Vec<_> = (1..=8)
            .flat_map(|i| [(i, NY / 2 + 1, pressure * H), (i, NY / 2, -pressure * H)])
            .collect();
        run_of(&[Plate::solve(NY, false, 100., &loads, slit(8))])
    };
    let table = pressed(2.).ask(about(FIRST)).unwrap();
    let reasons = table.reasons.join(" ");
    assert!(reasons.contains("as a pressure on the faces"), "{reasons}");
    refused(&pressed(30.), about(FIRST), "as a pressure on the faces");
}

/// The elements are chosen by places with 32 bits. A node that is on the largest circle can lack those beyond, and
/// then seems to be pulled.
#[test]
fn a_node_on_the_largest_circle_does_not_look_like_a_load() {
    use crate::analysis::body::{Body, Group};
    use crate::analysis::fracture::far::{free_force, End, Flux, Part};
    use crate::analysis::fracture::{Motion, Reader, Step, Stress};
    let block = Block::new(12, [8, 8, 1], [8., 8., 1.]);
    let far = |node: &u32| {
        let [x, y, _] = block.places[*node as usize];
        (x - 4.).hypot(y - 4.)
    };
    let near = |nodes: &Vec<u32>| nodes.iter().map(far).fold(f64::MAX, f64::min) < 2.;
    let kept: Vec<&Vec<u32>> = block.elements.iter().filter(|nodes| near(nodes)).collect();
    let body = Body {
        places: block.places.clone(),
        groups: vec![Group {
            element: Element::of(12).unwrap(),
            rule: Rule::of(12, 8, None).unwrap(),
            numbers: (0..kept.len() as u32).collect(),
            nodes: kept.iter().copied().flatten().copied().collect(),
        }],
    };
    let step = Step {
        displacement: &vec![[0.; 3]; block.places.len()],
        stress: Stress::Small(&vec![[1., 1., 0., 0., 0., 0.]; 8 * kept.len()]),
        energy: None,
        plastic_strain: None,
        motion: Motion::Static,
    };
    let end = End {
        place: [4., 4., 0.],
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        ends: [0., 1.],
        symmetry: None,
        core: 0.,
    };
    let left = |reach: f64| {
        let parts = vec![Part::Whole; kept.len()];
        let reader = Reader::new(&body, &step, None);
        free_force(
            &reader,
            &end,
            &[[1., reach]],
            &parts,
            &mut [Flux::default()],
        )
    };
    assert!(left(2. + 1e-7) < 1e-12);
    assert!(left(2.01) > 0.1);
}

/// Three steps in which the crack grows by an element each, at a part of the speed of shear waves.
fn growing(speed: f64, has_velocity: bool) -> Run {
    let mut run = run_of(&[8, 9, 10].map(cracked));
    let block = cracked(8).block();
    let still = |quantity: &str, unit: &str, run: &mut Run| {
        let none = block.at_nodes(|_| [0.; 3]);
        run.field(quantity, unit, none);
        let last = run.index["steps"][2]["fields"][quantity].clone();
        for step in 0..2 {
            run.index["steps"][step]["fields"][quantity] = last.clone();
        }
    };
    still("acceleration", "mm/s^2", &mut run);
    if has_velocity {
        still("velocity", "mm/s", &mut run);
    }
    run.index["analysis"] = "dynamic".into();
    let shear = 1e3 * (0.5 * E * 1e6 / (1. + NU) / 7850.).sqrt();
    for step in 0..3 {
        run.index["steps"][step]["time"] = (step as f64 * H / (speed * shear)).into();
    }
    run
}

#[test]
fn a_fast_crack_needs_the_velocities() {
    refused(
        &growing(0.4, false),
        about(FIRST),
        "grows at 0.40 of the speed",
    );
    let table = growing(0.2, false).ask(about(FIRST)).unwrap();
    let reasons = table.reasons.join(" ");
    assert!(reasons.contains("too high by about 0.9 %"), "{reasons}");
    assert!(
        reasons.contains("too high by 1.5 % for this one"),
        "{reasons}"
    );
    let slow = growing(0.01, false).ask(about(FIRST)).unwrap();
    assert!(!slow.reasons.join(" ").contains("speed of shear waves"));
    // With them J is there, and K is not that of a crack at rest.
    let table = growing(0.4, true).ask(about(FIRST)).unwrap();
    assert!(numbers(&table, J).iter().all(|j| *j > 0.));
    assert!(numbers(&table, K).iter().all(|k| k.is_nan()));
}

/// The displacement gradient around a crack that opens and moves steadily, with K = 1, and its change along the
/// growth. After Freund. Speeds are parts of that of shear waves.
fn steady(speed: f64, x: f64, y: f64) -> [[f64; 2]; 2] {
    let slower = (1. - 2. * NU) / (2. - 2. * NU);
    let along = (1. - slower * speed * speed).sqrt();
    let across = (1. - speed * speed).sqrt();
    let double = 1. + across * across;
    let rayleigh = 4. * along * across - double * double;
    let size = 1. / (0.5 * E / (1. + NU) * rayleigh * (2. * std::f64::consts::PI).sqrt());
    // The derivative of twice the root of z = x + i a y is 1 / root(z).
    let root = |a: f64| {
        let (r, angle) = (x.hypot(a * y).sqrt(), 0.5 * (a * y).atan2(x));
        [angle.cos() / r, -angle.sin() / r]
    };
    let ([p, q], [r, s]) = (root(along), root(across));
    let both = 2. * along * across;
    [
        [
            size * (double * p - both * r),
            size * (-double * along * q + both * across * s),
        ],
        [
            size * (-along * double * q + 2. * along * s),
            size * (-along * along * double * p + both * r),
        ],
    ]
}

/// What J from afar finds in the exact field of a steady crack, with and without the velocities, as parts of the known J.
/// The speed is a part of that of shear waves. Elements up to `half` from the line behind the end count as damaged.
fn of_steady_crack(speed: f64, half: f64) -> [Vec<Flux>; 2] {
    use crate::analysis::body::{Body, Group};
    use crate::analysis::fracture::far::{flux, look, End, Part};
    use crate::analysis::fracture::{Material, Motion, Reader, Step, Stress};
    const N: usize = 60;
    let block = Block::new(12, [N, N + 1, 1], [N as f64, N as f64 + 1., 1.]);
    let place = |[x, y, _]: Vector| [x - 0.5 * N as f64, y - 0.5 * (N as f64 + 1.)];
    let is_open = |n: &usize| n / N == N / 2 && n % N < N / 2;
    let kept: Vec<usize> = (0..block.elements.len()).filter(|n| !is_open(n)).collect();
    let material = Material {
        young: E,
        poisson: NU,
        is_plane_stress: false,
    };
    let density = 7.85e-9;
    let shear = (material.shear() / density).sqrt();
    // The displacement from its gradient, by the rule that u is of degree 1/2.
    let moved = |x: f64, y: f64| steady(speed, x, y).map(|row| 2. * (row[0] * x + row[1] * y));
    let at = |n: usize| place(block.places[n]);
    let nodes = || (0..block.places.len()).map(at);
    let small = 1e-4;
    let displacement: Vec<Vector> = nodes()
        .map(|[x, y]| moved(x, y))
        .map(|[u, v]| [u, v, 0.])
        .collect();
    // Half of the square is the kinetic energy.
    let factor = -speed * shear * density.sqrt();
    let velocity: Vec<Vector> = nodes()
        .map(|[x, y]| steady(speed, x, y).map(|row| factor * row[0]))
        .map(|[u, v]| [u, v, 0.])
        .collect();
    let acceleration: Vec<Vector> = nodes()
        .map(|[x, y]| {
            let ends = [x + small, x - small].map(|x| steady(speed, x, y));
            [0, 1].map(|i| (speed * shear).powi(2) * (ends[0][i][0] - ends[1][i][0]) / (2. * small))
        })
        .map(|[u, v]| [u, v, 0.])
        .collect();
    let rule = Rule::of(12, 8, None).unwrap();
    let element = Element::of(12).unwrap();
    let mut stress = Vec::new();
    for n in &kept {
        for point in &rule.points {
            let own = element.shape(point.at);
            let own = own.iter().zip(&block.elements[*n]);
            let x = own.fold([0.; 3], |sum, (share, node)| {
                plus(sum, times(*share, block.places[*node as usize]))
            });
            let [x, y] = place(x);
            let [xx, yy, zz, xy] = stress_of(steady(speed, x, y));
            stress.push([xx, yy, zz, xy, 0., 0.]);
        }
    }
    let body = Body {
        places: block.places.clone(),
        groups: vec![Group {
            element,
            rule,
            numbers: kept.iter().map(|n| *n as u32).collect(),
            nodes: kept
                .iter()
                .flat_map(|n| block.elements[*n].clone())
                .collect(),
        }],
    };
    let step = Step {
        displacement: &displacement,
        stress: Stress::Small(&stress),
        energy: None,
        plastic_strain: None,
        motion: Motion::Dynamic {
            density,
            acceleration: &acceleration,
        },
    };
    let reader = Reader::new(&body, &step, Some(&material));
    let end = End {
        place: [0.5 * N as f64, 0.5 * (N as f64 + 1.), 0.],
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        ends: [0., 1.],
        symmetry: None,
        core: 3.,
    };
    let part = |n: &usize| {
        let [x, y] = place(block.middle(*n));
        match x < 0. && y.abs() < half {
            true => Part::Damaged,
            false => Part::Whole,
        }
    };
    let parts: Vec<Part> = kept.iter().map(part).collect();
    let looks = look(&reader);
    let circles = [[6., 12.], [12., 18.], [18., 28.]];
    let wanted = crate::analysis::far_crack::release_of_speed(&material, speed) / material.plane();
    [Some(&velocity[..]), None].map(|velocity| {
        let mut all = flux(&reader, velocity, &end, &circles, &parts, &looks);
        for one in &mut all {
            one.j /= wanted;
            one.left_out /= wanted;
        }
        all
    })
}

#[test]
fn j_of_a_steady_fast_crack_is_that_of_freund() {
    for speed in [0.02, 0.3, 0.4, 0.5] {
        let all = of_steady_crack(speed, 0.);
        let [with, without] = all.map(|all| all.iter().map(|one| one.j).collect::<Vec<_>>());
        println!("{speed}: {with:.3?}, without the velocities {without:.3?}");
        assert!(
            with.iter().all(|j| (j - 1.).abs() < 0.005),
            "{speed}: {with:?}"
        );
        assert!(
            speed < 0.4 || without.iter().all(|j| *j > 1.04),
            "{speed}: {without:?}"
        );
    }
}

/// `NW_FRACTURE_RUNS=<folder> cargo test --release --lib growing_cracks_of_a_solver -- --ignored --nocapture`
/// takes the run `at2_growth` of that folder: a compact specimen of W = 50 mm in plane strain, a phase field (AT2)
/// with Gc = 2.7 kJ/m² and l = 1.5 mm, in elements of 0.5 mm. The crack jumps in step 13 and grows slowly then. The
/// other two runs have no J: `gtn_notch` names no work of the stress, and `explicit_erosion` has no room.
#[test]
#[ignore = "needs a folder of runs"]
fn growing_cracks_of_a_solver() {
    let root = std::path::PathBuf::from(std::env::var("NW_FRACTURE_RUNS").unwrap());
    let open = |case: &str| Views::default().open(root.join(case).as_path()).unwrap();
    let question = |damage: Value, element: u32, step: u64| {
        let analysis = json!({"kind": "far_crack", "cracks": {"damage": damage, "least": 5, "by": "faces"},
            "crack": {"step": step, "element": element}, "growth": [1, 0, 0], "is_plane_stress": false,
            "is_half": false, "distances": 6});
        read(json!({"analysis": analysis, "given": {"units": "m, kg, s"}}))
    };
    let field = json!({"value": {"field": "phi", "reduce": {"component": 0}, "is_above": true, "limit": 0.95,
        "points": "any"}});
    let run = open("at2_growth");
    let table = ask(&run, &question(field, 1463, 29)).unwrap();
    println!("{}", table.csv());
    let (j, spread) = (numbers(&table, J), numbers(&table, SPREAD));
    assert!(j[..13].iter().all(|j| j.is_nan()));
    // Gc (1 + h / 2l), and the work that went into the crack for each new area.
    for known in [3.15, 3.216] {
        assert!(
            j[13..].iter().all(|j| (j / known - 1.).abs() < 0.025),
            "{j:?}"
        );
    }
    assert!(spread[13..].iter().all(|part| *part < 0.03), "{spread:?}");
    assert!((numbers(&table, EXTENSION)[29] - 9.5e-3).abs() < 1e-5);

    let place = |name: &str| table.columns.iter().position(|column| column.name == name);
    let question_of = json!({
        "tables": [&table],
        "curve": {"from": "growth", "j": {"table": 0, "column": place(J)},
            "extension": {"table": 0, "column": place(EXTENSION), "unit": "m"}},
        "extension": "only_tearing",
        "specimen": {"kind": "compact", "width": 50., "crack": 25., "thickness": 1., "net_thickness": 1.,
            "unit": "mm"},
        "metal": {"yield_strength": 400., "ultimate_strength": 500., "unit": "MPa", "young": 210.,
            "young_unit": "GPa", "poisson": 0.3},
        "fronts": "uniform",
    });
    let found = crate::analysis::toughness::answer(&serde_json::from_value(question_of).unwrap());
    let found = found.unwrap().pop().unwrap();
    println!(
        "{:?} {:#?} {:#?}",
        found.singles, found.checks, found.reasons
    );
    assert!(found.singles.iter().all(|one| one.value.is_none()));

    let eroded = || json!("eroded");
    let why = ask(&open("gtn_notch"), &question(eroded(), 575, 5999)).unwrap_err();
    assert!(why.contains("work of the stress"), "{why}");
    let why = ask(&open("explicit_erosion"), &question(eroded(), 503, 330)).unwrap_err();
    assert!(why.contains("no room for J"), "{why}");
}

/// `cargo test --release --lib slots_and_holes -- --ignored --nocapture` prints J of slots against that of a sharp
/// crack, and of cracks near holes against the change of the energy.
#[test]
#[ignore = "measures only"]
fn slots_and_holes() {
    let answer = |run: &Run, first: usize| match run.ask(about(first)) {
        Ok(table) => {
            let warning = table.reasons.iter().find(|why| why.contains("w/a = "));
            let words = warning
                .map_or("", |why| &why[..why.len().min(150)])
                .to_string();
            (
                Some(numbers(&table, J)[0]),
                Some(numbers(&table, K)[0]),
                words,
            )
        }
        Err(why) => (None, None, why[..why.len().min(260)].to_string()),
    };
    for (long, across, wide) in [
        (10, 1, 20),
        (10, 3, 20),
        (10, 2, 25),
        (32, 1, 80),
        (32, 3, 80),
        (40, 1, 80),
    ] {
        let ny =
            2 * wide + 1 - across % 2 + usize::from(across % 2 == 1) - usize::from(across % 2 == 0);
        let low = (ny - across) / 2;
        let plate = Plate::wide([wide, ny], |i, j| {
            f64::from(u8::from(!(low..low + across).contains(&j) || i >= long))
        });
        let sharp = handbook(long as f64 / wide as f64) * H * wide as f64;
        let (j, _, words) = answer(&run_of(&[plate]), low * wide);
        println!(
            "{long} x {across}, a/W {:.2}: {:.3?} {words}",
            long as f64 / wide as f64,
            j.map(|j| j / sharp)
        );
    }
    let (wide, ny, long) = (80, 161, 32);
    let row = ny / 2;
    // Along the growth from the end, across it, and the radius.
    for hole in [
        None,
        Some((-4., 7., 4.3)),
        Some((8., 0., 3.3)),
        Some((-20., 12., 4.3)),
        Some((0., 20., 4.3)),
    ] {
        let is_hole = |i: usize, j: usize| {
            hole.is_some_and(|(x, y, r): (f64, f64, f64)| {
                (i as f64 + 0.5 - long as f64 - x).hypot(j as f64 - row as f64 - y) < r
            })
        };
        let solved = |long: usize| {
            Plate::wide([wide, ny], |i, j| {
                f64::from(u8::from(!is_hole(i, j) && (j != row || i >= long)))
            })
        };
        let truth = (solved(long + 1).energy - solved(long - 1).energy) / (2. * H);
        let first = (0..row * wide)
            .filter(|n| !is_hole(n % wide, n / wide))
            .count();
        let (j, k, words) = answer(&with_hole(&solved(long), is_hole), first);
        println!("hole {hole:?}: J {j:.4?} against {truth:.4}, K {k:.2?} {words}");
    }
}

#[test]
fn j_and_the_extension_of_the_crack_give_a_resistance_curve() {
    let run = run_of(&[8, 9, 10].map(cracked));
    let table = run.ask(about(FIRST)).unwrap();
    let place = |name: &str| table.columns.iter().position(|column| column.name == name);
    let question = |holds: &str| {
        serde_json::from_value(json!({
            "tables": [&table],
            "curve": {"from": "growth", "j": {"table": 0, "column": place(J)},
                "extension": {"table": 0, "column": place(EXTENSION)}},
            "extension": holds,
            "specimen": {"kind": "compact", "width": 1., "crack": 0.4, "thickness": 0.5,
                "net_thickness": 0.5, "unit": "mm"},
            "metal": {"yield_strength": 400., "ultimate_strength": 500., "unit": "MPa", "young": 200.,
                "young_unit": "GPa", "poisson": 0.3},
            "fronts": "uniform",
        }))
        .unwrap()
    };
    let answer = |holds| crate::analysis::toughness::answer(&question(holds));
    let found = answer("only_tearing").unwrap().pop().unwrap();
    let reasons = found.reasons.join(" ");
    for words in ["farthest place of the front", "damaged zone moves on"] {
        assert!(reasons.contains(words), "{words}: {reasons}");
    }
    assert_eq!(found.status, Status::Estimate);
    let empty =
        |check: &&crate::analysis::series::Checked| check.text.contains("This says nothing here");
    assert_eq!(found.checks.iter().filter(empty).count(), 1);
    let why = answer("with_blunting").unwrap_err();
    assert!(why.contains("holds only tearing"), "{why}");
}

#[test]
fn the_work_can_be_stopped() {
    let run = run_of(&[8, 9].map(cracked));
    let question = read(about(FIRST));
    let why = ask_with(&run.open(), &question, &|| true, &|_| ()).unwrap_err();
    assert_eq!(why, "Stopped.");
}

#[test]
fn a_large_deformation_needs_the_work_of_an_elastic_material() {
    let mut run = run_of(&[cracked(10)]);
    run.change("stress", "measure", "Cauchy".into());
    let table = run.ask(about(FIRST)).unwrap();
    let said = table.reasons.join(" ");
    assert!(
        said.contains("St. Venant") && said.contains("That strain is up to 0."),
        "{said}"
    );
    let own = numbers(&table, J);

    let work = plate_block().at_points(8, |_| vec![0.]);
    run.field("work_density", "MPa", work);
    let table = run.ask(about(FIRST)).unwrap();
    let said = table.reasons.join(" ");
    assert!(
        said.contains("J takes \"work_density\" as the work"),
        "{said}"
    );
    assert!(!said.contains("St. Venant"), "{said}");
    let other = numbers(&table, J)[0];
    assert!((other - own[0]).abs() > 0.05 * own[0], "{other} {own:?}");

    // Damage takes up some of that work, which the crack cannot get back.
    run.index["mesh"]["materials"] = material("elastic_with_damage");
    let table = run.ask(about(FIRST)).unwrap();
    near(&numbers(&table, J), &own, 1e-9);
    assert!(table.says("St. Venant"));
}

/// The status, and the sentence that gives the reason.
fn judged(run: &Run, question: Value) -> (Status, String) {
    let table = run.ask(question).unwrap();
    let mut said = table.reasons.iter();
    let first = said.find(|why| why.starts_with("This J is"));
    (table.status, first.unwrap().clone())
}

/// The table is on trial for these reasons and no other.
#[track_caller]
fn on_trial(run: &Run, question: Value, wanted: &[&str]) {
    assert_eq!(differs(run, question, wanted), Status::Trial);
}

/// The status of a table that is another one than all that were compared, for these reasons.
#[track_caller]
fn differs(run: &Run, question: Value, wanted: &[&str]) -> Status {
    let (status, said) = judged(run, question);
    let list = said.split_once("This run is another one: ");
    let list = list.unwrap_or_else(|| panic!("{said}")).1;
    let list = list.strip_suffix(". Do not decide from it alone.").unwrap();
    assert_eq!(list.split("; ").collect::<Vec<_>>(), wanted);
    status
}

#[track_caller]
fn is_estimate(run: &Run, question: Value) {
    let (status, said) = judged(run, question);
    assert!(said.starts_with("This J is an estimate."), "{said}");
    assert_eq!(status, Status::Estimate);
}

/// The band of damage as a phase field that the case names, with three elements over its length.
fn phase_field(rest: f64, model: Value) -> Run {
    phase_field_of(&banded(10, rest, 1.), model, (3. * H).into())
}

fn phase_field_of(plate: &Plate, model: Value, length: Value) -> Run {
    let mut run = band_of(plate);
    run.regions(vec![1; plate.nx * plate.ny], Value::Null);
    run.index["regions"] = json!([{"id": 1, "kind": "elastic", "model": "Elastic", "E": 200e3, "nu": NU,
        "damage": {"damage": {"model": model, "length": length, "Gc": 2.7}}}]);
    run
}

fn of_phase_field() -> Value {
    let mut question = of_band();
    question["given"] = json!({"units": "mm, t, s"});
    question
}

#[test]
fn a_kind_of_crack_that_was_compared_is_an_estimate() {
    // With a step before the load, which shows nothing about the crack.
    let idle = Plate::solve(NY, false, 0., &[], slit(8));
    let run = run_of(&[idle, cracked(8), cracked(9)]);
    is_estimate(&run, about(FIRST));
    let mut question = with(about(FIRST), "is_by_distance", true.into());
    question["steps"] = json!([1]);
    is_estimate(&run, question);
    for model in ["AT1", "AT2", "AT2 (Miehe)"] {
        is_estimate(&phase_field(1e-7, model.into()), of_phase_field());
    }

    // Forces that are not in balance are worse than both.
    let mut run = run_of(&[cracked(8)]);
    let plate = cracked(8);
    let uneven = plate.block().at_points(8, |place| {
        let [i, j] = [place[0], place[1]].map(|x| (x / H).floor() as usize);
        let part = 1. + 0.005 * ((7 * i + 3 * j) % 5) as f64;
        plate.stress(place).iter().map(|x| part * x).collect()
    });
    run.field("stress", "MPa", uneven);
    let (status, said) = judged(&run, about(FIRST));
    assert_eq!(status, Status::NotBalanced);
    assert!(said.starts_with("This J is an estimate."), "{said}");
    run.index["mesh"]["materials"] = material("von_mises");
    let flow = plate_block().at_points(8, |_| vec![0.]);
    run.field("equivalent_plastic_strain", "", flow);
    let (status, said) = judged(&run, about(FIRST));
    assert_eq!(status, Status::NotBalanced);
    assert!(said.starts_with("This J is on trial."), "{said}");
}

#[test]
fn what_the_run_says_can_keep_j_on_trial() {
    let run = || run_of(&[cracked(8)]);
    let ask = || about(FIRST);
    on_trial(&growing(0.01, true), ask(), &["it is not static"]);
    let small = "its strain is not taken as small";
    let mut large = run();
    large.change("stress", "measure", "Cauchy".into());
    // The forces of this stress act on the deformed body, where they are not in balance.
    assert_eq!(differs(&large, ask(), &[small]), Status::NotBalanced);
    let mut large = run();
    large.index["run"] = json!({"deformation": "large"});
    on_trial(&large, ask(), &[small]);
    let thin = with(ask(), "is_plane_stress", true.into());
    on_trial(&run(), thin, &["it is taken as plane stress"]);

    let law = "its material is not named as linear elastic";
    let none = || plate_block().at_points(8, |_| vec![0.]);
    let mut metal = run();
    metal.index["mesh"]["materials"] = material("von_mises");
    metal.field("equivalent_plastic_strain", "", none());
    on_trial(&metal, ask(), &[law]);

    // The work of an elastic stress, so that J is right.
    let bytes = std::fs::read(metal.folder.path().join("stress-0")).unwrap();
    let stress: Vec<f64> = (bytes.chunks_exact(8))
        .map(|x| f64::from_le_bytes(x.try_into().unwrap()))
        .collect();
    let work = stress.chunks_exact(6).map(|row| {
        let [x, y, z, xy] = [row[0], row[1], row[2], row[3]];
        let shear = 2. * (1. + NU) * xy * xy;
        (x * x + y * y + z * z - 2. * NU * (x * y + y * z + z * x) + shear) / (2. * E)
    });
    metal.field("work_density", "MPa", work.collect());
    let taken = "J takes the work density of the run";
    on_trial(&metal, ask(), &[law, taken]);
    metal.index["mesh"]["materials"] = Value::Null;
    let unknown = [law, taken, "its elastic constants are not known"];
    on_trial(
        &metal,
        ask(),
        &[
            &unknown[..],
            &["the stress along the front is not that of plane strain, or not known"],
        ]
        .concat(),
    );

    // One other element that has nothing to do with the crack.
    let mut other = run();
    let one = Block::new(25, [1, 1, 1], [H; 3]).moved(|x| plus(x, [0.9, 1.4, 0.]));
    let folder = other.folder.path().to_path_buf();
    let add = |entry: &mut Value, bytes: Vec<u8>, count: u64| {
        let file = folder.join(entry["file"].as_str().unwrap());
        let all = [std::fs::read(&file).unwrap(), bytes].concat();
        std::fs::write(file, all).unwrap();
        entry["shape"][0] = (entry["shape"][0].as_u64().unwrap() + count).into();
    };
    let mesh = &mut other.index["mesh"];
    let first = mesh["points"]["shape"][0].as_u64().unwrap() as i32;
    let places = one.places.iter().flatten();
    let places = places.flat_map(|x| x.to_le_bytes()).collect();
    add(&mut mesh["points"], places, 20);
    let fields = &mut other.index["steps"][0]["fields"];
    add(&mut fields["displacement"], vec![0; 20 * 24], 20);
    add(&mut fields["stress"], vec![0; 8 * 48], 1);
    add(&mut fields["eroded"], vec![0; 4], 1);
    let nodes = one.elements[0].iter().map(|node| first + *node as i32);
    let mut cells = other.whole("other", &[1, 20], nodes);
    cells["vtk_type"] = 25.into();
    let all = other.index["mesh"]["cells"].as_array_mut().unwrap();
    all.push(cells);
    on_trial(&other, ask(), &["it has other elements"]);

    let half = Plate::solve(16, true, 100., &[], |i, j| {
        f64::from(u8::from(j > 0 || i >= 8))
    });
    let is_half = with(about(0), "is_half", true.into());
    // One element across it is two in the whole body.
    let wide = "the crack is more than one element wide";
    on_trial(&run_of(&[half]), is_half, &["it is a half model", wide]);
}

#[test]
fn what_the_damage_is_can_keep_j_on_trial() {
    let mut soft = run_of(&[cracked(8)]);
    soft.index["mesh"]["materials"] = material("elastic_with_damage");
    let both = "its material can also be damaged where it is not eroded";
    on_trial(&soft, about(FIRST), &[both]);

    let unnamed = "its crack is neither eroded nor a phase field that the case names as AT1 or AT2";
    on_trial(&band(1e-7, 1.), of_band(), &[unnamed]);
    for model in ["cohesive".into(), Value::Null] {
        on_trial(&phase_field(1e-7, model), of_phase_field(), &[unnamed]);
    }
    // A phase field of the case is not every field that somebody follows.
    let mut other = phase_field(1e-7, "AT2".into());
    let own = other.index["regions"][0]["damage"]["damage"].take();
    other.index["regions"][0]["damage"] = json!({"phi": own});
    on_trial(&other, of_phase_field(), &[unnamed]);

    let mut mixed = phase_field(1e-7, "AT2".into());
    mixed.erode(
        (0..NX * NY)
            .map(|n| (FIRST..FIRST + 3).contains(&n))
            .collect(),
    );
    let eroded = "elements of the crack are eroded too";
    on_trial(&mixed, of_phase_field(), &[eroded]);

    let wide = Plate::wide([40, 41], |i, j| {
        f64::from(u8::from(!(20..22).contains(&j) || i >= 20))
    });
    let is_wide = "the crack is more than one element wide";
    on_trial(&run_of(&[wide]), about(20 * 40), &[is_wide]);
    let spots = Plate::wide([40, 41], |i, j| match (j, i) {
        (20, 0..24) | (19 | 21, 26) => 0.,
        _ => 1.,
    });
    let more = "other damage is near the end of the crack";
    on_trial(&run_of(&[spots]), about(20 * 40), &[more]);
}

#[test]
fn what_a_step_shows_can_keep_j_on_trial() {
    let flows = "the material flows";
    let mut run = run_of(&[cracked(8)]);
    let flow = plate_block().at_points(8, |[x, y, _]| {
        let far = (x - 0.4).hypot(y - 0.5 * H * NY as f64);
        vec![if far < 0.06 { 0.01 } else { 0. }]
    });
    run.field("equivalent_plastic_strain", "", flow);
    on_trial(&run, about(FIRST), &[flows]);

    // Free sides take a part of the stress along the front.
    let plate = cracked(8);
    let mut run = run_of(&[cracked(8)]);
    let stress = plate.block().at_points(8, |place| {
        let mut all = plate.stress(place);
        all[2] *= 0.8;
        all
    });
    run.field("stress", "MPa", stress);
    let plain = "the stress along the front is not that of plane strain, or not known";
    on_trial(&run, about(FIRST), &[plain]);

    // Without a force nothing can be checked either.
    let idle = run_of(&[Plate::solve(NY, false, 0., &[], slit(8))]);
    let status = differs(&idle, about(FIRST), &["it has no load"]);
    assert_eq!(status, Status::Unchecked);
    let refused = "J does not hold in this step";
    let question = with(of_phase_field(), "is_by_distance", true.into());
    on_trial(&phase_field(1e-2, "AT2".into()), question, &[refused]);
}

/// Forces that are the same on both sides of the plane of the crack shear it, and those of the tension open it.
#[test]
fn a_crack_that_is_sheared_stays_on_trial() {
    let plate = |tension: f64, shear: f64| {
        let row = |j: usize| [(0, j, shear), (NX / 2, j, -2. * shear), (NX, j, shear)];
        let loads = [row(5), row(NY - 5)].concat();
        Plate::solve(NY, false, tension, &loads, slit(8))
    };
    let slides = "the sides of the crack slide by more than 10 % of their opening, or do not open";
    // Shear alone does not change J when the growth is turned, so that change says nothing.
    let sheared = run_of(&[plate(0., 100.)]);
    on_trial(&sheared, about(FIRST), &[slides]);
    let said = sheared.ask(about(FIRST)).unwrap().reasons.join(" ");
    assert!(!said.contains("slides as well as opens"), "{said}");
    on_trial(&run_of(&[plate(-100., 0.)]), about(FIRST), &[slides]);
    // J of each mode alone goes with the square of its factor, so both give the load for a part of KII in KI.
    let j = |run: &Run| numbers(&run.ask(about(FIRST)).unwrap(), J)[0];
    let equal = 100. * (j(&run_of(&[plate(100., 0.)])) / j(&sheared)).sqrt();
    is_estimate(&run_of(&[plate(100., 0.07 * equal)]), about(FIRST));
    on_trial(
        &run_of(&[plate(100., 0.14 * equal)]),
        about(FIRST),
        &[slides],
    );
    // The step is named when it is not all of them.
    let both = run_of(&[plate(100., 0.), plate(0., 100.)]);
    let of_step = format!("{slides} (in step 1)");
    on_trial(&both, about(FIRST), &[&of_step]);
}

/// The displacement near the end of a crack in plane strain, for the three modes.
fn near_field([one, two, three]: [f64; 3], x: f64, y: f64) -> Vector {
    let shear = 0.5 * E / (1. + NU);
    let kappa = 3. - 4. * NU;
    let size = (x.hypot(y) / (2. * std::f64::consts::PI)).sqrt() / (2. * shear);
    let (sin, cos) = (0.5 * y.atan2(x)).sin_cos();
    [
        size * (one * cos * (kappa - 1. + 2. * sin * sin)
            + two * sin * (kappa + 1. + 2. * cos * cos)),
        size * (one * sin * (kappa + 1. - 2. * cos * cos)
            - two * cos * (kappa - 1. - 2. * sin * sin)),
        size * 4. * three * sin,
    ]
}

#[test]
fn the_sides_of_a_crack_show_all_three_modes() {
    use crate::analysis::body::{Body, Group};
    use crate::analysis::fracture::far::{apart, End, Part};
    use crate::analysis::fracture::{Motion, Reader, Step, Stress};
    const N: usize = 40;
    let block = Block::new(12, [N, N + 1, 1], [N as f64, N as f64 + 1., 1.]);
    let place = |[x, y, _]: Vector| [x - 0.5 * N as f64, y - 0.5 * (N as f64 + 1.)];
    let is_open = |n: &usize| n / N == N / 2 && n % N < N / 2;
    let kept: Vec<usize> = (0..block.elements.len()).filter(|n| !is_open(n)).collect();
    let body = Body {
        places: block.places.clone(),
        groups: vec![Group {
            element: Element::of(12).unwrap(),
            rule: Rule::of(12, 8, None).unwrap(),
            numbers: kept.iter().map(|n| *n as u32).collect(),
            nodes: kept
                .iter()
                .flat_map(|n| block.elements[*n].clone())
                .collect(),
        }],
    };
    let end = End {
        place: [0.5 * N as f64, 0.5 * (N as f64 + 1.), 0.],
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        ends: [0., 1.],
        symmetry: None,
        core: 3.,
    };
    let parts = vec![Part::Whole; kept.len()];
    // `turn` is a small one of the whole body, about the axis of the front.
    let sides_of = |parts: &[Part], modes: [f64; 3], turn: f64| {
        let moved: Vec<Vector> = block
            .places
            .iter()
            .map(|at| {
                let [x, y] = place(*at);
                plus(near_field(modes, x, y), [-turn * y, turn * x, 0.])
            })
            .collect();
        let step = Step {
            displacement: &moved,
            stress: Stress::Small(&vec![[0.; 6]; 8 * kept.len()]),
            energy: None,
            plastic_strain: None,
            motion: Motion::Static,
        };
        let reader = Reader::new(&body, &step, None);
        apart(&reader, &end, [4., 16.], parts)
    };
    let ratios_of = |parts: &[Part], modes: [f64; 3], turn: f64| {
        let [along, across, front] = sides_of(parts, modes, turn).unwrap();
        assert!(across > 0.);
        [along / across, front / across]
    };
    let ratios = |modes: [f64; 3], turn: f64| ratios_of(&parts, modes, turn);
    let open = ratios([1., 0., 0.], 0.);
    assert!(open.iter().all(|part| part.abs() < 1e-9), "{open:?}");
    // The opening of mode I is about 1e-5 here.
    let turned = ratios([1., 0., 0.], 1e-3);
    assert!(turned.iter().all(|part| part.abs() < 1e-6), "{turned:?}");
    for part in [0.1, 0.5] {
        let [along, _] = ratios([1., part, 0.], 0.);
        assert!((along / part - 1.).abs() < 0.15, "{along}");
        let [_, front] = ratios([1., 0., part], 0.);
        assert!((front * (1. - NU) / part - 1.).abs() < 0.15, "{front}");
    }

    // Damage on the upper side only, so that the elements that are left there lie farther from the end.
    let is_soft = |n: &usize| n / N > N / 2 && n % N > N / 2 - 10;
    let soft = kept.iter().map(|n| match is_soft(n) {
        true => Part::Damaged,
        false => Part::Whole,
    });
    let soft: Vec<Part> = soft.collect();
    let [still, _] = ratios_of(&soft, [1., 0.2, 0.], 0.);
    assert!((still / 0.2 - 1.).abs() < 0.15, "{still}");
    for turn in [-1e-3, 1e-3, 0.1] {
        let [turned, _] = ratios_of(&soft, [1., 0.2, 0.], turn);
        assert!((turned - still).abs() < 1e-6, "{turn}: {turned} {still}");
    }

    // Whole elements of one side only near the end, or only away from the crack. Its field is steep there.
    let mixed = [1., 0.12, 0.];
    let [wanted, _] = ratios(mixed, 0.);
    assert!(wanted > 0.11, "{wanted}");
    let places: [fn(f64, f64) -> bool; 2] = [|x, _| x > -5., |_, y| y.abs() > 4.];
    for (n, is_there) in places.into_iter().enumerate() {
        for side in [1., -1.] {
            let left = kept.iter().map(|n| {
                let [x, y] = place(block.middle(*n));
                match y * side < 0. || is_there(x, y) {
                    true => Part::Whole,
                    false => Part::Damaged,
                }
            });
            let left: Vec<Part> = left.collect();
            for turn in [0., 1e-3] {
                let [own, _] = ratios_of(&left, mixed, turn);
                assert!(
                    (own / wanted - 1.).abs() < 0.04,
                    "{n} {side}: {own} {wanted}"
                );
            }
        }
    }
    // Without a place that both sides have, nobody can see it, also when the elements are neighbours.
    for from in [-10., -6.] {
        let apart_only = kept.iter().map(|n| {
            let [x, y] = place(block.middle(*n));
            match (y > 0. && x > -6.) || (y < 0. && x < from) {
                true => Part::Whole,
                false => Part::Damaged,
            }
        });
        let apart_only: Vec<Part> = apart_only.collect();
        assert!(sides_of(&apart_only, mixed, 0.).is_none(), "{from}");
    }
}

/// Materials of regions 1, 2 and so on: Young's modulus in GPa and Poisson's ratio.
fn materials(all: &[(f64, f64)]) -> Value {
    let of = |(n, (young, ratio)): (usize, &(f64, f64))| {
        let mut own = material("elastic")[0].take();
        own["region"] = (n + 1).into();
        own["youngs_modulus"] = (*young).into();
        own["poissons_ratio"] = (*ratio).into();
        own
    };
    all.iter().enumerate().map(of).collect()
}

/// As in a run in which only a layer may fail.
#[test]
fn the_region_of_the_eroded_elements_says_nothing() {
    let eroded = (0..NX * NY).map(|n| 1 + i32::from((FIRST..FIRST + 10).contains(&n)));
    let mut run = run_of(&[cracked(10)]);
    let wanted = run.ask(about(FIRST)).unwrap();
    run.regions(eroded.collect(), materials(&[(200., NU), (1., 0.1)]));
    let own = run.ask(about(FIRST)).unwrap();
    let [own_table, wanted] = [&own, &wanted].map(|table| serde_json::to_value(table).unwrap());
    assert_eq!(own_table, wanted);
    assert_eq!(own.status, Status::Estimate);
    assert_eq!(missing(&run.facts(about(FIRST))), "");

    // Nothing is asked about a part that has nothing to do with the crack, also before the growth is known.
    let far = (0..NX * NY).map(|n| 1 + i32::from(n / NX == NY - 1));
    let mut run = run_of(&[cracked(10)]);
    run.regions(far.collect(), materials(&[(200., NU)]));
    let why = missing(&run.facts(with(about(FIRST), "growth", Value::Null)));
    assert!(why.contains("Say in which direction"), "{why}");
    assert!(!why.contains("region 2"), "{why}");
}

const WIDE: [usize; 2] = [40, 41];
/// The lowest element of a crack in the middle row of such a plate.
const LOW: usize = 40 * 20;

/// The crack jumps from the left half of a plate, which is region 1, into the right one, region 2.
#[test]
fn a_crack_that_grows_into_another_region() {
    let plates = |rest: f64| {
        [10, 28].map(|long| {
            Plate::wide(WIDE, |i, j| match (j, i) {
                (20, i) if i < long => 0.,
                (_, 20..) => rest,
                _ => 1.,
            })
        })
    };
    let halves = || (0..40 * 41).map(|n| 1 + i32::from(n % 40 >= 20)).collect();
    let chosen_in = |step: u64| {
        let mut question = about(LOW);
        question["analysis"]["crack"]["step"] = step.into();
        question
    };
    // Of one material they are no border for the crack, whichever step it was chosen in.
    let mut run = run_of(&plates(1.));
    let wanted = numbers(&run.ask(about(LOW)).unwrap(), J);
    run.regions(halves(), materials(&[(200., NU), (200., NU)]));
    for step in [0, 1] {
        near(
            &numbers(&run.ask(chosen_in(step)).unwrap(), J)[1..],
            &wanted[1..],
            1e-9,
        );
    }
    // The constants of the first are wrong in the second, so there is no J with them.
    let mut run = run_of(&plates(0.9));
    run.regions(halves(), materials(&[(200., NU), (180., NU)]));
    let table = run.ask(about(LOW)).unwrap();
    let j = numbers(&table, J);
    assert!(j[0] > 0. && j[1].is_nan(), "{j:?}");
    let said = table.reasons.join(" ");
    assert!(
        said.contains("another material, that of region 2"),
        "{said}"
    );
}

/// 64.1 GPa times 1000 is not 64100 MPa in the last digit. The other region begins three elements behind the end.
#[test]
fn constants_in_other_units_are_the_same() {
    let plate = Plate::wide(WIDE, slit_at(20, 28));
    let mut run = run_of(std::slice::from_ref(&plate));
    let stress = plate.block().at_points(8, |place| {
        plate
            .stress(place)
            .iter()
            .map(|x| 64.1 / 200. * x)
            .collect()
    });
    run.field("stress", "MPa", stress);
    let parts = (0..40 * 41).map(|n| 1 + i32::from(n % 40 < 25));
    let mut constants = materials(&[(64.1, NU), (64.1, NU)]);
    run.regions(parts.collect(), constants.clone());
    let wanted = run.ask(about(LOW)).unwrap();
    constants[1]["youngs_modulus"] = 64100.into();
    constants[1]["modulus_unit"] = "MPa".into();
    run.index["mesh"]["materials"] = constants;
    let own = run.ask(about(LOW)).unwrap();
    near(&numbers(&own, J), &numbers(&wanted, J), 1e-9);
}

/// Damage that fades out around the end of a crack of so many elements, up to `reach`, and a ring of it farther out.
fn faded(long: usize, reach: f64, ring: Option<[f64; 2]>) -> Plate {
    Plate::wide(WIDE, |i, j| {
        let far = (i as f64 + 0.5 - long as f64).hypot(j as f64 - 20.);
        match (j, i) {
            (20, i) if i < long => 0.,
            _ if far < reach => 0.3 + 0.45 * far / reach,
            _ if ring.is_some_and(|[from, to]| (from..to).contains(&far)) => 0.6,
            _ => 1.,
        }
    })
}

#[test]
fn damage_that_fades_out_around_the_end_belongs_to_it() {
    let run = |plate: Plate| {
        let mut run = run_of(&[plate]);
        run.index["mesh"]["materials"] = material("elastic_with_damage");
        run
    };
    // It reaches over half of the way to the side of the part. It moves on with the crack, so J is the change of
    // the energy with both.
    let table = run(faded(20, 10., None)).ask(about(LOW)).unwrap();
    let energy = [19, 21].map(|long| faded(long, 10., None).energy);
    let known = (energy[1] - energy[0]) / (2. * H);
    let part = numbers(&table, J)[0] / known;
    assert!((part - 1.).abs() < 0.02, "{part}");
    let nearest = numbers(&table, "smallest distance from the end of the crack")[0];
    assert!(nearest > 10. * H, "{nearest}");

    // Across a gap it is something else, though there would be room for J around both.
    let why = run(faded(20, 5., Some([8.5, 10.])))
        .ask(about(LOW))
        .unwrap_err();
    assert!(
        why.contains("no room for J") && why.contains("does not fit its strain"),
        "{why}"
    );
}

/// Damage ahead of the end over 8 elements, and a patch above it that whole elements keep apart.
#[test]
fn damage_that_only_lies_as_near_does_not_belong_to_the_end() {
    let plate = |link: bool| {
        Plate::wide(WIDE, |i, j| match (j, i) {
            (20, i) if i < 20 => 0.,
            (19..=21, 20..=27) => 0.6,
            (26..=29, 18..=21) => 0.6,
            (22..=25, 21) if link => 0.6,
            _ => 1.,
        })
    };
    let run = |link: bool| {
        let mut run = run_of(&[plate(link)]);
        run.index["mesh"]["materials"] = material("elastic_with_damage");
        run
    };
    let why = run(false).ask(about(LOW)).unwrap_err();
    assert!(
        why.contains("no room for J") && why.contains("does not fit its strain"),
        "{why}"
    );
    // Over a row of damaged elements it is one zone.
    let table = run(true).ask(about(LOW)).unwrap();
    let nearest = numbers(&table, "smallest distance from the end of the crack")[0];
    assert!(nearest > 9.5 * H, "{nearest}");
}

#[test]
fn the_width_near_the_end_counts_by_the_elements_across() {
    let is_wide = "the crack is more than one element wide";
    // Elements that are four times as long as wide.
    let slot = |rows: std::ops::Range<usize>, ny: usize| {
        run_of(&[Plate::stretched([20, ny], 4., |i, j| {
            f64::from(u8::from(!rows.contains(&j) || i >= 10))
        })])
    };
    is_estimate(&slot(40..41, 81), about(20 * 40));
    on_trial(&slot(40..42, 82), about(20 * 40), &[is_wide]);

    // A crack that was one element wide for most of its length.
    let plate = |wide: std::ops::Range<usize>| {
        run_of(&[Plate::wide(WIDE, |i, j| match (j, i) {
            (20, i) if i < 24 => 0.,
            (21, i) if wide.contains(&i) => 0.,
            _ => 1.,
        })])
    };
    for wide in [20..24, 21..24, 17..20] {
        on_trial(&plate(wide), about(LOW), &[is_wide]);
    }
}

/// A row of elements that goes up by one now and then is one element wide.
#[test]
fn an_inclined_crack_is_one_element_wide() {
    let steps = Plate::wide(WIDE, |i, j| match (j, i) {
        (19, 0..13) | (20, 12..24) => 0.,
        _ => 1.,
    });
    is_estimate(&run_of(&[steps]), about(40 * 19));
}

/// The stress along the front is that of plane strain in each place, and not only in the mean.
#[test]
fn a_stress_along_the_front_that_is_too_large_or_uneven_is_not_plane_strain() {
    let plate = cracked(8);
    let changed = |part: &dyn Fn(usize) -> f64| {
        let mut run = run_of(&[cracked(8)]);
        let stress = plate.block().at_points(8, |place| {
            let mut all = plate.stress(place);
            all[2] *= part((place[0] / H) as usize + (place[1] / H) as usize);
            all
        });
        run.field("stress", "MPa", stress);
        run
    };
    let plain = "the stress along the front is not that of plane strain, or not known";
    is_estimate(&changed(&|_| 1.05), about(FIRST));
    on_trial(&changed(&|_| 1.25), about(FIRST), &[plain]);
    // Above and below in turn, so that the sum is right.
    let uneven = |n: usize| if n.is_multiple_of(2) { 1.3 } else { 0.7 };
    on_trial(&changed(&uneven), about(FIRST), &[plain]);
}

/// What a step without a load shows by itself counts as in any other.
#[test]
fn a_step_with_little_load_still_shows_erosion_flow_and_width() {
    let unloaded = |rows: usize| {
        Plate::solve(NY, false, 0.1, &[], move |i, j| {
            f64::from(u8::from(!(NY / 2..NY / 2 + rows).contains(&j) || i >= 8))
        })
    };
    let run = |rows: usize| run_of(&[cracked(8), unloaded(rows)]);
    is_estimate(&run(1), about(FIRST));
    let wide = "the crack is more than one element wide (in step 1)";
    on_trial(&run(2), about(FIRST), &[wide]);

    let mut flown = run(1);
    let flow = plate_block().at_points(8, |[x, y, _]| {
        let far = (x - 0.4).hypot(y - 0.5 * H * NY as f64);
        vec![if far < 0.06 { 0.01 } else { 0. }]
    });
    flown.field("equivalent_plastic_strain", "", flow);
    let none = plate_block().at_points(8, |_| vec![0.]);
    let mut first = flown.index["steps"][1]["fields"]["equivalent_plastic_strain"].clone();
    first["file"] = flown.floats("no-flow", &[NX * NY, 8], none)["file"].take();
    flown.index["steps"][0]["fields"]["equivalent_plastic_strain"] = first;
    on_trial(&flown, about(FIRST), &["the material flows (in step 1)"]);

    // A phase field whose elements are eroded once the load is gone.
    let mut field = phase_field(1e-7, "AT2".into());
    let damage = field.index["steps"][0]["fields"]["damage"].clone();
    let plate = Plate::solve(NY, false, 0.1, &[], |i, j| match j == NY / 2 && i < 10 {
        true => 1e-7,
        false => 1.,
    });
    plate.add_to(&mut field, &plate.block());
    field.index["steps"][1]["fields"]["damage"] = damage;
    is_estimate(&field, of_phase_field());
    let some = (0..NX * NY).map(|n| (FIRST..FIRST + 3).contains(&n));
    field.erode(some.collect());
    let eroded = "elements of the crack are eroded too (in step 1)";
    on_trial(&field, of_phase_field(), &[eroded]);
}

/// The work of the elastic stress of a plate, as a solver gives it for any law.
fn work_of(plate: &Plate) -> Vec<f64> {
    plate.block().at_points(8, |place| {
        let part = plate.stiffness[(place[1] / H) as usize * plate.nx + (place[0] / H) as usize];
        let all = plate.stress(place);
        let [x, y, z, xy] = [all[0], all[1], all[2], all[3]];
        let shear = 2. * (1. + NU) * xy * xy;
        let square = x * x + y * y + z * z - 2. * NU * (x * y + y * z + z * x) + shear;
        vec![if part > 0. {
            square / (2. * E * part)
        } else {
            0.
        }]
    })
}

/// As the solvers of NumerixWeave write an index.
fn without_units(run: &mut Run) {
    run.index["mesh"]["length_unit"] = Value::Null;
    for step in run.index["steps"].as_array_mut().unwrap() {
        for field in step["fields"].as_object_mut().unwrap().values_mut() {
            field["unit"] = Value::Null;
        }
    }
}

/// The end of the crack touches region 1 above and region 2 below.
#[test]
fn an_end_between_two_unknown_materials_has_no_j() {
    let plate = Plate::wide(WIDE, |i, j| f64::from(u8::from(j != 20 || i >= 20)));
    let mut run = run_of(&[plate]);
    run.field(
        "work_density",
        "MPa",
        work_of(&Plate::wide(WIDE, slit_at(20, 20))),
    );
    let halves = (0..40 * 41).map(|n| 1 + i32::from(n / 40 <= 20));
    run.regions(halves.collect(), Value::Null);
    let mut of = |materials: [i32; 2]| {
        let region = |id: usize| json!({"id": id, "material": materials[id - 1], "kind": "hyperelastic", "model": "NeoHookean"});
        run.index["regions"] = json!([region(1), region(2)]);
        let facts = run.facts(about(LOW));
        (run.ask(about(LOW)), facts.analyses[0].missing.join(" "))
    };
    let (table, why) = of([4, 4]);
    assert!(numbers(&table.unwrap(), J)[0] > 0.);
    assert_eq!(why, "");
    let (table, why) = of([4, 5]);
    let words = "lies in regions 1, 2, and nobody says that they are of one material";
    assert!(why.contains(words), "{why}");
    let refused = table.unwrap_err();
    assert!(refused.contains(words), "{refused}");
}

/// The crack jumps from region 1 into region 2, whose laws have no constants that Studio knows.
#[test]
fn constants_that_nobody_knows_are_not_the_same() {
    let run = |regions: Value| {
        let plates = [10, 28]
            .map(|long| Plate::wide(WIDE, |i, j| f64::from(u8::from(j != 20 || i >= long))));
        let block = plates[0].block();
        let mut run = Run::new(&block, "static");
        run.index["mesh"]["length_unit"] = "mm".into();
        for plate in &plates {
            plate.add_to(&mut run, &block);
            run.field("work_density", "MPa", work_of(plate));
            run.erode(plate.eroded());
        }
        let halves = (0..40 * 41).map(|n| 1 + i32::from(n % 40 >= 20));
        run.regions(halves.collect(), Value::Null);
        run.index["regions"] = regions;
        run
    };
    let rubber = |id: i32, material: Value| json!({"id": id, "material": material, "kind": "hyperelastic", "model": "NeoHookean"});
    let second = |regions: Value| {
        let table = run(regions).ask(about(LOW)).unwrap();
        (numbers(&table, J), table.reasons.join(" "))
    };
    for other in [json!(5), Value::Null] {
        let (j, said) = second(json!([rubber(1, json!(4)), rubber(2, other)]));
        assert!(j[0] > 0. && j[1].is_nan(), "{j:?}");
        assert!(
            said.contains("grown into region 2, and nobody says that its material is the same"),
            "{said}"
        );
    }
    // The number of the material in the index is the same.
    let (j, _) = second(json!([rubber(1, json!(4)), rubber(2, json!(4))]));
    assert!(j[1] > j[0], "{j:?}");
    // But not when the constants are known to be others.
    let elastic = |id: i32, young: f64| json!({"id": id, "material": 4, "kind": "elastic", "model": "Elastic", "E": young, "nu": NU});
    let mut other = run(json!([elastic(1, 200e3), elastic(2, 180e3)]));
    without_units(&mut other);
    let table = other.ask(about(LOW)).unwrap();
    let (j, said) = (numbers(&table, J), table.reasons.join(" "));
    assert!(j[0] > 0. && j[1].is_nan(), "{j:?}");
    assert!(
        said.contains("another material, that of region 2"),
        "{said}"
    );
    // Metals with the same constants can still flow at another stress.
    let metal = |id: i32| {
        json!({"id": id, "kind": "elastic-plastic", "model": "PowerLawModel", "E": 200e3, "nu": NU,
            "eos": false, "criterion": "von Mises"})
    };
    let mut flown = run(json!([metal(1), metal(2)]));
    without_units(&mut flown);
    for step in flown.index["steps"].as_array_mut().unwrap() {
        let mut none = step["fields"]["work_density"].clone();
        none["file"] = "none".into();
        none["quantity"] = "equivalent_plastic_strain".into();
        step["fields"]["none"] = none;
    }
    flown.floats("none", &[40 * 41, 8], vec![0.; 40 * 41 * 8]);
    let j = numbers(&flown.ask(about(LOW)).unwrap(), J);
    assert!(j[0] > 0. && j[1].is_nan(), "{j:?}");
}

/// `cargo test --release --lib j_from_afar_in_a_million_elements -- --ignored --nocapture` says how long a step takes.
#[test]
#[ignore = "takes long without --release"]
fn j_from_afar_in_a_million_elements() {
    const N: usize = 1000;
    let size = N as f64;
    let block = Block::new(12, [N, N, 1], [size, size, 1.]);
    let place = |[x, y, _]: Vector| [x - 0.5 * size, y - 0.5 * size - 0.5];
    let moved = |at: Vector| {
        let [x, y] = place(at);
        let [u, v] = steady(0.01, x, y).map(|row| 2. * (row[0] * x + row[1] * y));
        [u, v, 0.]
    };
    let stress = |at: Vector| {
        let [x, y] = place(at);
        let [xx, yy, zz, xy] = stress_of(steady(0.01, x, y));
        vec![xx, yy, zz, xy, 0., 0.]
    };
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    let first = N * (N / 2);
    run.step()
        .field("displacement", "mm", block.at_nodes(moved))
        .field("stress", "MPa", block.at_points(8, stress))
        .erode(
            (0..N * N)
                .map(|n| (first..first + N / 2).contains(&n))
                .collect(),
        )
        .regions(vec![1; N * N], materials(&[(200., NU)]));
    for n in 1..5 {
        let mut step = run.index["steps"][0].clone();
        step["step"] = n.into();
        run.index["steps"].as_array_mut().unwrap().push(step);
    }
    let opened = run.open();
    let question = with(about(first), "farthest", 20.into());
    // The first question also reads the mesh.
    for steps in [json!([0]), json!([0]), json!([0, 1, 2, 3, 4])] {
        let mut question = question.clone();
        question["steps"] = steps.clone();
        let start = std::time::Instant::now();
        let table = ask(&opened, &read(question)).unwrap();
        let time = start.elapsed().as_millis();
        println!("{time} ms for steps {steps}, J {:?}", numbers(&table, J));
    }
}

/// The same plate. Each step has the same J and status, whichever step the crack was chosen in.
#[test]
fn the_step_of_the_choice_does_not_decide_about_a_stripe() {
    let plates = [10, 18, 24].map(|long| Plate::wide(WIDE, slit_at(20, long)));
    let mut run = run_of(&plates);
    let stripe = (0..40 * 41).map(|n| 1 + i32::from(n % 40 == 13));
    run.regions(stripe.collect(), materials(&[(200., NU), (200., NU)]));
    let opened = run.open();
    let of_step = |chosen: u64, step: u64| {
        let mut question = about(LOW);
        question["analysis"]["crack"]["step"] = chosen.into();
        question["steps"] = json!([step]);
        match ask(&opened, &read(question)) {
            Ok(table) => (
                numbers(&table, J),
                format!("{:?} {}", table.status, table.reasons[0]),
            ),
            Err(why) => (Vec::new(), why),
        }
    };
    for step in 0..3 {
        let all = [0, 1, 2].map(|chosen| of_step(chosen, step));
        assert_eq!(all[1], all[0], "step {step}");
        assert_eq!(all[2], all[0], "step {step}");
        // In the first one the stripe is still ahead and leaves no room.
        assert_eq!(all[0].0.is_empty(), step == 0, "{all:?}");
    }
}

/// Region 1 with a stripe of region 2 across it, one element wide. The crack goes through both.
#[test]
fn a_stripe_that_the_crack_has_gone_through_is_no_border() {
    let plates = || {
        [10, 18, 24].map(|long| Plate::wide(WIDE, |i, j| f64::from(u8::from(j != 20 || i >= long))))
    };
    let wanted = numbers(&run_of(&plates()).ask(about(LOW)).unwrap(), J);
    let stripe = |n: usize| 1 + i32::from(n % 40 == 13);
    let mut run = run_of(&plates());
    let same = [(200., NU), (200., NU), (1., 0.1)];
    run.regions((0..40 * 41).map(stripe).collect(), materials(&same));
    // In the first step the stripe is still ahead, where every region ends the distances.
    let own = numbers(&run.ask(about(LOW)).unwrap(), J);
    near(&own[1..], &wanted[1..], 1e-9);
    // The eroded elements lie in a layer of their own.
    let layer = |n: usize| {
        if n / 40 == 20 && n % 40 < 24 {
            3
        } else {
            stripe(n)
        }
    };
    run.regions((0..40 * 41).map(layer).collect(), materials(&same));
    let mut question = about(LOW);
    question["analysis"]["crack"]["step"] = 2.into();
    near(
        &numbers(&run.ask(question).unwrap(), J)[2..],
        &wanted[2..],
        1e-9,
    );
    // With other constants it stays a border.
    run.regions(
        (0..40 * 41).map(stripe).collect(),
        materials(&[(200., NU), (180., NU)]),
    );
    let table = run.ask(about(LOW)).unwrap();
    let said = table.reasons.join(" ");
    assert!(numbers(&table, J)[1].is_nan(), "{said}");
    assert!(said.contains("region 2 begins there"), "{said}");
}

#[test]
fn a_phase_field_needs_a_length_of_three_elements() {
    let run = |length: Value| phase_field_of(&banded(10, 1e-7, 1.), "AT2".into(), length);
    for length in [3., 6., 12.] {
        is_estimate(&run((length * H).into()), of_phase_field());
    }
    let coarse = "the elements near the end of the crack are larger than a third of the length of the phase field";
    for length in [2., 2.9] {
        on_trial(&run((length * H).into()), of_phase_field(), &[coarse]);
    }
    let unnamed = "the case does not name the length of its phase field";
    for length in [Value::Null, 0.into(), "short".into()] {
        on_trial(&run(length), of_phase_field(), &[unnamed]);
    }
    // The longest edge counts, here the one along the crack.
    let long = |length: f64| {
        let plate = Plate::stretched([20, 81], 4., |i, j| match j == 40 && i < 10 {
            true => 1e-7,
            false => 1.,
        });
        phase_field_of(&plate, "AT2".into(), (length * H).into())
    };
    let first = |mut question: Value| {
        question["analysis"]["crack"]["element"] = (20 * 40).into();
        question
    };
    on_trial(&long(6.), first(of_phase_field()), &[coarse]);
    is_estimate(&long(12.), first(of_phase_field()));
}

/// Larger elements beyond the length of the field do not count, and a turned mesh has the same edges.
#[test]
fn only_the_elements_near_the_end_are_compared_with_the_length() {
    use crate::analysis::fracture::far::End;
    use crate::analysis::window::{edge_near, Tip};
    // Rows of half a millimetre up to 2 mm from the crack, and of 2 mm from there on.
    let graded = |y: f64| match y - 5. {
        y if y.abs() > 2. => 5. + y.signum() * (2. + 4. * (y.abs() - 2.)),
        y => 5. + y,
    };
    let block = Block::new(12, [20, 20, 1], [10., 10., 1.]);
    let (sin, cos) = 0.3_f64.sin_cos();
    let turned = |[x, y, z]: Vector| [cos * x - sin * y, sin * x + cos * y, z];
    let block = block.moved(|[x, y, z]| turned([x, graded(y), z]));
    let run = Run::new(&block, "static");
    let opened = run.open();
    let solid = opened.solid().unwrap();
    let tip = Tip {
        far: 0.,
        size: 0.5,
        end: End {
            place: turned([5., 5., 0.]),
            axes: [turned([1., 0., 0.]), turned([0., 1., 0.]), [0., 0., 1.]],
            ends: [0., 1.],
            symmetry: None,
            core: 0.,
        },
    };
    let all: Vec<u32> = (0..400).collect();
    let edge = |reach: f64| edge_near(&solid, &all, &tip, reach).unwrap();
    near(&[edge(1.5), edge(4.), edge(0.1)], &[0.5, 2., 0.5], 1e-5);
}

/// The rows of a crack count by the height of each element, however different they are.
#[test]
fn two_rows_of_different_heights_are_two() {
    let two = Block::new(12, [10, 2, 1], [10., 2., 1.]);
    let two = two.moved(|[x, y, z]| [x, if y > 1.5 { 6. } else { y }, z]);
    let own = [
        rows_across(two.clone(), 0..20, 10.),
        rows_across(two, 0..10, 10.),
    ];
    near(&own, &[2., 1.], 1e-5);
}

/// Also when their borders go to and fro, or up along the crack.
#[test]
fn two_rows_of_distorted_elements_are_two() {
    let block = || Block::new(12, [10, 2, 1], [10., 2., 1.]);
    let uneven = |x: f64| if x % 2. < 0.5 { 0.5 } else { -0.5 };
    let to_and_fro = block().moved(|[x, y, z]| [x, y + uneven(x) * f64::from(y == 1.), z]);
    let upwards = block().moved(|[x, y, z]| [x, y + 0.5 * x, z]);
    let own = [to_and_fro, upwards].map(|block| rows_across(block, 0..20, 10.));
    near(&own, &[2., 2.], 1e-5);
}

/// Most elements are so short that the others have more of them along it than any memory holds.
#[test]
fn the_width_does_not_count_the_length_in_short_elements() {
    let long = |i: f64| if i > 6. { i - 6. } else { 1e-20 * i };
    let graded = Block::new(12, [10, 2, 1], [10., 2., 1.]);
    let graded = graded.moved(|[x, y, z]| [-long(10. - x), y, z]);
    let own = [
        rows_across(graded.clone(), 0..10, 0.),
        rows_across(graded, 0..20, 0.),
    ];
    near(&own, &[1., 2.], 1e-5);
}

/// The rows of some elements as a crack along x, which ends at a place.
fn rows_across(block: Block, members: std::ops::Range<u32>, far: f64) -> f64 {
    use crate::analysis::fracture::far::End;
    use crate::analysis::window::{rows_of, Tip};
    let tip = Tip {
        far,
        size: 1.,
        end: End {
            place: [far, 0., 0.],
            axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            ends: [0., 1.],
            symmetry: None,
            core: 0.,
        },
    };
    let run = Run::new(&block, "static");
    let opened = run.open();
    let solid = opened.solid().unwrap();
    rows_of(&solid, &members.collect::<Vec<_>>(), &tip, 10.).unwrap()
}

const COARSE: &str = "the elements near the end of the crack are larger than a third of the length of the phase field";

/// Nine small elements ahead of the end of a phase field, a longer one, and small ones again. The length of the field
/// is given in small ones too, and J is taken from eight of them.
fn with_a_large_element(large: f64, length: f64) -> (Run, Value) {
    let widths = (0..30).map(|i| if i == 19 { large } else { 1. }).collect();
    let plate = Plate::graded((widths, 41), |i, j| match j == 20 && i < 10 {
        true => 1e-7,
        false => 1.,
    });
    let mut question = with(of_phase_field(), "farthest", (8. * H).into());
    question["analysis"]["crack"]["element"] = (30 * 20).into();
    question["analysis"]["distances"] = 3.into();
    let run = phase_field_of(&plate, "AT2".into(), (length * H).into());
    (run, question)
}

/// The elements over the length of a field count also where J is not taken from them.
#[test]
fn a_large_element_beyond_the_distances_of_j_is_seen() {
    let of = |large: f64| with_a_large_element(large, 12.);
    let (run, question) = of(1.);
    is_estimate(&run, question);
    let (run, question) = of(5.);
    on_trial(&run, question, &[COARSE]);
}

/// The corners of the large element are a little farther away than its side.
#[test]
fn an_element_that_is_only_partly_within_the_length_is_seen() {
    let of = |large: f64| with_a_large_element(large, 9.01);
    let (run, question) = of(1.);
    is_estimate(&run, question);
    let (run, question) = of(5.);
    on_trial(&run, question, &[COARSE]);
}

/// The region behind the end has a field with a shorter length, which says nothing about the elements ahead.
#[test]
fn each_element_is_compared_with_the_length_of_its_own_region() {
    let of = |large: f64| {
        let (mut run, question) = with_a_large_element(large, 12.);
        let parts = (0..30 * 41).map(|n| 1 + i32::from(n % 30 >= 5));
        run.regions(parts.collect(), Value::Null);
        let mut other = run.index["regions"][0].clone();
        other["id"] = 2.into();
        run.index["regions"][0]["damage"]["damage"]["length"] = (3. * H).into();
        run.index["regions"].as_array_mut().unwrap().push(other);
        (run, question)
    };
    let (run, question) = of(1.);
    is_estimate(&run, question);
    let (run, question) = of(5.);
    on_trial(&run, question, &[COARSE]);
}

/// Damage that touches the damage around the end over an edge only.
#[test]
fn damage_that_shares_only_an_edge_does_not_belong_to_the_end() {
    let run = |link: bool| {
        let plate = Plate::wide(WIDE, |i, j| match (j, i) {
            (20, i) if i < 20 => 0.,
            (19..=21, 20..=27) => 0.6,
            (22..=23, 28..=29) => 0.6,
            (22, 27) if link => 0.6,
            _ => 1.,
        });
        let mut run = run_of(&[plate]);
        run.index["mesh"]["materials"] = material("elastic_with_damage");
        run
    };
    let why = run(false).ask(about(LOW)).unwrap_err();
    assert!(
        why.contains("no room for J") && why.contains("does not fit its strain"),
        "{why}"
    );
    let table = run(true).ask(about(LOW)).unwrap();
    let nearest = numbers(&table, "smallest distance from the end of the crack")[0];
    assert!(nearest > 10.5 * H, "{nearest}");
}

/// A plate with a crack that carries nearly nothing.
const BAND: [usize; 2] = [32, 30];

fn with_band(is_in: impl Fn(usize, usize) -> bool) -> Plate {
    Plate::wide(BAND, |i, j| if is_in(i, j) { 1e-7 } else { 1. })
}

/// About the crack with its lowest element.
fn of_lowest(plate: &Plate) -> Value {
    let lowest = plate.stiffness.iter().position(|part| *part < 0.1);
    let mut question = of_band();
    question["analysis"]["crack"]["element"] = lowest.into();
    question
}

/// How far from the middle line of such a plate a row is, on both sides alike.
fn away(j: usize) -> usize {
    if j >= BAND[1] / 2 {
        j - BAND[1] / 2
    } else {
        BAND[1] / 2 - 1 - j
    }
}

/// The rows of a band do not all end at the same place. Its beginning is thinner, so the mean width says too little
/// about its end.
#[test]
fn the_blunt_end_of_a_band_is_no_branch() {
    // Four rows whose first part has only the inner two.
    let j_of = |ends: [usize; 4], thin: usize| {
        let plate = with_band(|i, j| {
            let end = j.checked_sub(13).and_then(|row| ends.get(row));
            end.is_some_and(|end| i < *end) && (away(j) == 0 || i >= thin)
        });
        let found = band_of(&plate).ask(of_lowest(&plate));
        let table = found.unwrap_or_else(|why| panic!("{ends:?}: {why}"));
        numbers(&table, J)[0]
    };
    let bounds = [15, 16, 18].map(|end| (end, j_of([end; 4], 0)));
    let of = |end: usize| bounds.iter().find(|(own, _)| *own == end).unwrap().1;
    // The inner rows lead, or an outer one. Behind the end the band is straight up to where all of it is in the wake.
    for (ends, thin) in [
        ([16, 18, 18, 17], 13),
        ([16, 18, 18, 16], 12),
        ([15, 17, 18, 15], 12),
        ([18, 18, 16, 16], 9),
        ([18, 16, 16, 18], 9),
    ] {
        // More than with all rows as short as the shortest, and less than with all as long as the longest.
        let least = of(*ends.iter().min().unwrap());
        let own = j_of(ends, thin);
        assert!(least < own && own < of(18), "{ends:?}: {least} {own}");
    }
}

/// Two arms that part at a small angle, from a band of four rows and from one of two.
#[test]
fn a_crack_that_starts_to_branch_has_no_j() {
    // Each arm goes away from the middle by a row over so many columns.
    for (columns, long, half) in [(4, 12, 2), (5, 15, 2), (3, 9, 2), (4, 12, 1), (3, 9, 1)] {
        let plate = with_band(|i, j| match i.checked_sub(20 - long) {
            None => away(j) < half,
            Some(along) => {
                // An arm goes on at the side of its last element, so that faces connect it.
                let up = [along.saturating_sub(1) / columns, along / columns];
                i < 20 && (up[0]..up[1] + half).contains(&away(j))
            }
        });
        let why = band_of(&plate).ask(of_lowest(&plate)).unwrap_err();
        assert!(
            why.contains("a bend or a branch of the crack is there"),
            "{columns} {long} {half}: {why}"
        );
    }
}

/// The band goes up by five rows a few elements behind its end.
#[test]
fn a_bend_near_the_end_of_a_band_has_no_j() {
    for straight in [4, 6] {
        let plate = with_band(|i, j| match j {
            8..=11 => i < 14,
            12 => (10..14).contains(&i),
            13..=16 => (10..14 + straight).contains(&i),
            _ => false,
        });
        let why = band_of(&plate).ask(of_lowest(&plate)).unwrap_err();
        assert!(
            why.contains("a bend or a branch of the crack is there"),
            "{straight}: {why}"
        );
    }
}

/// The damage around the end touches it, so it begins at 0. The branch behind it takes the room.
#[test]
fn what_takes_the_room_is_named_with_its_distance() {
    let plate = |branch: std::ops::RangeInclusive<usize>| {
        Plate::wide(WIDE, move |i, j| match (j, i) {
            (20, i) if i < 24 => 0.,
            (21..=24, 18) if branch.contains(&j) => 0.,
            (18..=22, 23..=26) => 0.6,
            _ => 1.,
        })
    };
    let ask = |plate: Plate| {
        let mut run = run_of(&[plate]);
        run.index["mesh"]["materials"] = material("elastic_with_damage");
        run.ask(about(LOW))
    };
    assert!(ask(plate(0..=0)).is_ok());
    let why = ask(plate(21..=24)).unwrap_err();
    // The nearest corner of the first element that is not in the wake.
    let at = format!(
        "a bend or a branch of the crack is there, at {}",
        short_of(H * 5_f64.hypot(2.5))
    );
    assert!(why.contains(&at), "{at}: {why}");
    assert!(!why.contains("does not fit"), "{why}");

    // The other end of the crack is nearer than the elements that stay free around it.
    let short = Plate::wide(WIDE, |i, j| {
        f64::from(u8::from(j != 20 || !(20..23).contains(&i)))
    });
    let why = run_of(&[short]).ask(about(LOW + 20)).unwrap_err();
    assert!(why.contains("other end"), "{why}");
    assert!(!why.contains("at 0.") || why.contains("at 0.15"), "{why}");
}

fn short_of(x: f64) -> f64 {
    crate::analysis::window::short(x)
}

/// A plate that swings, with a band of two rows whose inner nodes move by themselves. `ringing` is their speed in mm/s
/// and their acceleration in mm/s².
fn with_ringing(plate: &Plate, mass: f64, rows: std::ops::Range<usize>, ringing: [f64; 2]) -> Run {
    let block = plate.block();
    let mut run = band_of(plate);
    run.index["analysis"] = "dynamic".into();
    let node = |x: f64| (x / H).round() as usize;
    // As uneven as noise, and the same in each run.
    let noise = |n: usize| (12.9898 * n as f64).sin() * 43758.5453 % 1.;
    let is_inner = |i: usize, j: usize| {
        rows.contains(&j)
            && j > rows.start
            && plate.stiffness[j * plate.nx + i.min(plate.nx - 1)] < 0.1
            && i > 0
    };
    let of = |[x, y, _]: Vector| {
        let (i, j) = (node(x), node(y));
        (is_inner(i, j), j * (plate.nx + 1) + i)
    };
    // The density is 7.85e-9 t/mm³.
    let pushed = block.at_nodes(|at| {
        let (rings, n) = of(at);
        let [u, v] = plate.moved[n].map(|u| -mass / 7.85e-9 * u);
        let more = if rings { ringing[1] } else { 0. };
        [u + more * noise(n), v + more * noise(n + 7), 0.]
    });
    let speed = block.at_nodes(|at| {
        let (rings, n) = of(at);
        let own = if rings { ringing[0] } else { 0. };
        [own * noise(n + 3), own * noise(n + 5), 0.]
    });
    run.field("acceleration", "mm/s^2", pushed)
        .field("velocity", "mm/s", speed);
    run
}

/// The parts of J by distance: of the damaged elements, and of their inertia.
const LOAD: &str = "part of J from the stress and strain of the damaged elements";
const LEFT: &str = "inertia and kinetic energy of the damaged elements, not in J";

#[test]
fn the_nodes_of_broken_elements_ring_and_say_nothing_about_j() {
    let mass = 4e3;
    let plate = Plate::swing(BAND, false, 100., &[], mass, |i, j| {
        match away(j) == 0 && i < 15 {
            true => 1e-7,
            false => 1.,
        }
    });
    let ask = |ringing: [f64; 2], is_by_distance: bool| {
        let question = with(of_lowest(&plate), "is_by_distance", is_by_distance.into());
        with_ringing(&plate, mass, 14..16, ringing)
            .ask(question)
            .unwrap()
    };
    let rings = [1e5, 1e10];
    let [still, table] = [[0.; 2], rings].map(|ringing| ask(ringing, false));
    near(&numbers(&table, J), &numbers(&still, J), 1e-3);
    let inertia = "inertia and kinetic energy, as a part of J";
    near(&numbers(&table, inertia), &numbers(&still, inertia), 1e-3);
    let said = |table: &Series| table.reasons.join(" ").contains("J leaves out the inertia");
    assert!(said(&table) && !said(&still));
    assert!(table.says("The inertia and the kinetic energy of damaged elements are left out of J"));

    // Each distance has the load of the band, and by itself what was left out.
    let [still, table] = [[0.; 2], rings].map(|ringing| ask(ringing, true));
    near(&numbers(&table, LOAD), &numbers(&still, LOAD), 1e-9);
    let left = numbers(&table, LEFT);
    let most = left.iter().fold(0_f64, |most, x| most.max(x.abs()));
    let j = numbers(&table, "J").iter().sum::<f64>() / left.len() as f64;
    assert!(most > 0.05 * j, "{left:?}");
    let words = format!("which are {:.1} % of J at one", 100. * most / j);
    assert!(table.reasons.join(" ").contains(&words), "{words}");
}

/// The limits for what J leaves out: a damaged band behind a steady crack moves with the body and does not ring.
#[test]
fn a_band_that_moves_with_a_steady_crack_has_little_of_j() {
    let mut masses = Vec::new();
    for (speed, most) in [(0.4, 0.12), (0.5, 0.205)] {
        for half in [2., 4., 6., 8., 10., 12.] {
            let all = &of_steady_crack(speed, half)[0];
            for own in all {
                let words = format!("{speed} {half}: {own:?}");
                assert!((own.j + own.left_out - 1.).abs() < 0.005, "{words}");
                let by_mass = -own.left_out / own.mass;
                assert!((0.5 * most..most).contains(&by_mass), "{words}");
                // The error of J at the two limits.
                assert!(own.mass > 0.1 || own.j < 1.025, "{words}");
                assert!(own.mass > 0.25 || own.j < 1.055, "{words}");
                masses.push(own.mass);
            }
            assert!(all.windows(2).all(|two| two[1].j < two[0].j), "{all:?}");
        }
    }
    for (low, high) in [(0., 0.1), (0.1, 0.25), (0.25, 0.35), (0.4, 0.5)] {
        let is_there = masses.iter().any(|mass| (low..high).contains(mass));
        assert!(is_there, "{low} to {high}: {masses:?}");
    }
}

/// A wide zone that has lost a third of its stiffness swings with the body.
#[test]
fn the_mass_of_a_wide_damaged_zone_is_not_left_out_in_silence() {
    let mass = 1.2e4;
    let said = |reach: f64, ringing: [f64; 2]| {
        let plate = Plate::swing(BAND, false, 100., &[], mass, |i, j| {
            let around = (i as f64 - 14.5).hypot(away(j) as f64 + 0.5);
            match i < 15 {
                true if away(j) == 0 => 1e-7,
                true if away(j) + 1 < 15 - i => 0.66,
                _ if around < reach => 0.66,
                _ => 1.,
            }
        });
        let question = with(of_lowest(&plate), "is_by_distance", true.into());
        let run = with_ringing(&plate, mass, 14..16, ringing);
        let table = run.ask(question).unwrap();
        let refused = table.checks.iter().filter(|check| !check.holds);
        let refused: Vec<String> = refused.map(|check| check.text.clone()).collect();
        (refused.join(" "), table.reasons.join(" "))
    };
    let words = "nobody can tell their ringing from their motion";
    // A wedge behind the end, and with it all around the end.
    let rings = [2e5, 2e10];
    for ringing in [[0.; 2], rings] {
        let (refused, reasons) = said(0., ringing);
        assert!(
            !refused.contains(words) && reasons.contains(words),
            "{refused} {reasons}"
        );
        assert!(
            reasons.contains("J is too high: by up to 5 % for a crack that runs steadily"),
            "{reasons}"
        );
    }
    let (refused, _) = said(6., rings);
    assert!(
        refused.contains(words) && refused.contains("25.0 % is allowed"),
        "{refused}"
    );
}

/// A plate of unit elements at rest, 20 by 20, around the end of a crack along x. Gives J for a circle around it, of a
/// density of 1.
fn at_rest(
    is_damaged: impl Fn(f64, f64) -> bool,
    speed: impl Fn(f64, f64) -> f64,
    circles: &[[f64; 2]],
) -> Vec<Flux> {
    at_rest_around([10., 10., 0.], is_damaged, speed, circles)
}

fn at_rest_around(
    place: Vector,
    is_damaged: impl Fn(f64, f64) -> bool,
    speed: impl Fn(f64, f64) -> f64,
    circles: &[[f64; 2]],
) -> Vec<Flux> {
    use crate::analysis::body::{Body, Group};
    use crate::analysis::fracture::far::{flux, look, End, Part};
    use crate::analysis::fracture::{Motion, Reader, Step, Stress};
    let block = Block::new(12, [20, 20, 1], [20., 20., 1.]);
    let still = vec![[0.; 3]; block.places.len()];
    let velocity = block
        .places
        .iter()
        .map(|[x, y, _]| [0., speed(x - 10., y - 10.), 0.]);
    let velocity: Vec<Vector> = velocity.collect();
    let body = Body {
        places: block.places.clone(),
        groups: vec![Group {
            element: Element::of(12).unwrap(),
            rule: Rule::of(12, 8, None).unwrap(),
            numbers: (0..400).collect(),
            nodes: block.elements.concat(),
        }],
    };
    let step = Step {
        displacement: &still,
        stress: Stress::Small(&vec![[0.; 6]; 8 * 400]),
        energy: None,
        plastic_strain: None,
        motion: Motion::Dynamic {
            density: 1.,
            acceleration: &still,
        },
    };
    let end = End {
        place,
        axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        ends: [0., 1.],
        symmetry: None,
        core: 3.,
    };
    let part = |n: usize| {
        let [x, y, _] = block.middle(n);
        match is_damaged(x - 10., y - 10.) {
            true => Part::Damaged,
            false => Part::Whole,
        }
    };
    let parts: Vec<Part> = (0..400).map(part).collect();
    let reader = Reader::new(&body, &step, None);
    flux(
        &reader,
        Some(&velocity),
        &end,
        circles,
        &parts,
        &look(&reader),
    )
}

/// The mean velocity is that of the body, without the nodes that ring.
#[test]
fn nodes_that_ring_do_not_move_the_body() {
    let circles = [[4., 6.], [6., 8.]];
    let band = |x: f64, y: f64| x < 0. && y.abs() < 1.;
    let inner = |x: f64, y: f64| f64::from(u8::from(x < -3.5 && y.abs() < 0.5));
    let found = at_rest(band, inner, &circles);
    assert!(
        found.iter().all(|one| one.j == 0. && one.across == 0.),
        "{found:?}"
    );
    // Without a whole element nothing is left of J, and it is still a number.
    let found = at_rest(|_, _| true, inner, &circles);
    assert!(
        found.iter().all(|one| one.j == 0. && one.mass == 1.),
        "{found:?}"
    );
}

/// Elements that a circle only touches do not count as a whole.
#[test]
fn the_mass_of_damaged_elements_is_that_within_the_circle() {
    let is_damaged = |x: f64, y: f64| x < 0. && (x > -5. && y.abs() < 3. || y.abs() < 1.);
    let mass = at_rest(is_damaged, |_, _| 0., &[[3., 6.]])[0].mass;
    // 30 elements, and what two rows have between 5 and 6 behind the end.
    let known =
        (30. + 2. * (6_f64.powi(2) - 0.25).sqrt() - 10.) / (6_f64.powi(2) * std::f64::consts::PI);
    assert!((mass / known - 1.).abs() < 0.02, "{mass} {known}");
}

/// The crack leaves the plane of symmetry by an element. With the other half these are two arms.
#[test]
fn an_arm_beside_the_plane_of_symmetry_is_a_branch() {
    let plate = |ends: [std::ops::Range<usize>; 2]| {
        Plate::solve(16, true, 100., &[], move |i, j| {
            f64::from(u8::from(!ends.get(j).is_some_and(|own| own.contains(&i))))
        })
    };
    let ask = |ends| run_of(&[plate(ends)]).ask(with(about(0), "is_half", true.into()));
    // Two rows from the plane on are a band.
    assert!(numbers(&ask([0..11, 0..11]).unwrap(), J)[0] > 0.);
    let why = ask([0..4, 3..11]).unwrap_err();
    assert!(
        why.contains("a bend or a branch of the crack is there"),
        "{why}"
    );
}

/// A side is 8.5 elements away. Another crack begins 9 elements ahead, and three elements before it stay free.
#[test]
fn another_crack_beyond_a_side_still_needs_its_free_elements() {
    let plate = |other: std::ops::Range<usize>| {
        Plate::wide([40, 17], move |i, j| {
            f64::from(u8::from(j != 8 || (i >= 20 && !other.contains(&i))))
        })
    };
    let found = |other| {
        let run = run_of(&[plate(other)]);
        run.facts(about(8 * 40)).found.join(" ")
    };
    let up_to = |x: f64| format!("up to {} mm", short_of(H * x));
    let alone = found(0..0);
    assert!(alone.contains(&up_to(8.5)), "{alone}");
    let both = found(29..33);
    assert!(both.contains(&up_to(9_f64.hypot(0.5) - 3.)), "{both}");
    // Farther away it takes nothing.
    let both = found(32..36);
    assert!(both.contains(&up_to(8.5)), "{both}");
}

/// Another region begins 8 elements ahead, and the other crack lies in it a little farther.
#[test]
fn another_crack_in_another_region_still_needs_its_free_elements() {
    let found = |other: std::ops::Range<usize>| {
        let plate = Plate::wide([40, 17], move |i, j| match j == 8 {
            true if i < 20 || other.contains(&i) => 1e-7,
            _ => 1.,
        });
        let question = of_lowest(&plate);
        let mut run = band_of(&plate);
        let regions = (0..40 * 17).map(|n| if n % 40 < 28 { 1 } else { 2 });
        let mut laws = materials(&[(200., NU), (180., NU)]);
        for law in laws.as_array_mut().unwrap() {
            law["kind"] = "elastic_with_damage".into();
        }
        run.regions(regions.collect(), laws);
        run.facts(question).found.join(" ")
    };
    let up_to = |x: f64| format!("up to {} mm", short_of(H * x));
    let alone = found(0..0);
    assert!(alone.contains(&up_to(8_f64.hypot(0.5))), "{alone}");
    let both = found(29..33);
    assert!(both.contains(&up_to(9_f64.hypot(0.5) - 3.)), "{both}");
}

/// No node of the element lies in the circle, and still a part of the element does.
#[test]
fn an_element_without_a_node_in_the_circle_has_mass_there() {
    let middle = [10.5, 10.5, 0.];
    let found = at_rest_around(middle, |_, _| true, |_, _| 0., &[[0.3, 0.6]]);
    assert_eq!(found[0].mass, 1.);
}

/// The mass has a sentence of its own, so a step that left out more of J does not hide it.
#[test]
fn the_doubt_about_the_mass_stays_beside_steps_with_little_mass() {
    use crate::analysis::far_crack::left_out;
    use crate::analysis::sharp_crack::Said;
    let of = |left: f64, mass: f64| {
        let one = Flux {
            j: 1.,
            left_out: left,
            mass,
            ..Flux::default()
        };
        left_out(&[one], 1.)
    };
    let mut said = Said::default();
    for (step, (left, mass)) in [(0.03, 0.2), (0.3, 0.02)].into_iter().enumerate() {
        for (size, text) in of(left, mass).unwrap() {
            said.add(step as u64, size, &text);
        }
    }
    let said = said.sentences(2).collect::<Vec<_>>().join(" ");
    for words in ["30.0 % of J", "20.0 % of the mass"] {
        assert!(said.contains(words), "{words}: {said}");
    }
    // The limits themselves: a tenth is said, and a quarter is not refused.
    let is_said = |mass: f64| {
        let doubts = of(0.03, mass).unwrap();
        doubts.iter().any(|(_, text)| text.contains("of the mass"))
    };
    assert!(is_said(0.1) && !is_said(0.0999) && is_said(0.25));
    assert!(of(0.03, 0.2501).is_err());
}
