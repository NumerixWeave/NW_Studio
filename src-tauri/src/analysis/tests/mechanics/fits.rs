//! Wrong units and wrong constants, which the strain of the run shows.

use super::*;

const MODULUS: f64 = 210e3;
const RATIO: f64 = 0.3;
/// The largest strain along the bar in the last step.
const LARGEST: f64 = 1e-3;

/// What a run stores beside its stress.
#[derive(Clone, Copy)]
struct Stored {
    /// Of the strain, against that of the displacement.
    times: f64,
    /// About z, before any load, in radians.
    turned: f64,
    /// Along x, in all steps.
    prestress: f64,
}

const PLAIN: Stored = Stored {
    times: 1.,
    turned: 0.,
    prestress: 0.,
};

/// A bar of 40 x 10 x 4 mm that is bent and pulled in two steps, in mm and MPa. The index names no unit
/// of the mesh.
fn bent(stored: Stored) -> (Run, Block) {
    let block = Block::new(12, [16, 4, 2], [40., 10., 4.]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]
        .as_object_mut()
        .unwrap()
        .remove("length_unit");
    let (sine, cosine) = stored.turned.sin_cos();
    for step in 1..3 {
        let bend = LARGEST * f64::from(step) / 2. / 10.;
        // Pure bending: u = b x y, v = -b x²/2 - ν b (y² - z²)/2, w = -ν b y z.
        let moved = |[x, y, z]: Vector| {
            let v = -0.5 * bend * (x * x + RATIO * (y * y - z * z));
            [bend * x * y, v, -RATIO * bend * y * z]
        };
        let turn = |[x, y, z]: Vector| [cosine * x - sine * y, sine * x + cosine * y, z];
        let displacement = block.at_nodes(|x| plus(turn(plus(x, moved(x))), times(-1., x)));
        run.step()
            .field(
                "stress",
                "MPa",
                block.at_points(8, |[_, y, _]| {
                    vec![MODULUS * bend * y + stored.prestress, 0., 0., 0., 0., 0.]
                }),
            )
            .field("displacement", "mm", displacement);
        let strain = block.at_points(8, |[_, y, _]| {
            let along = stored.times * bend * y;
            vec![along, -RATIO * along, -RATIO * along, 0., 0., 0.]
        });
        let mut strain = run.floats(&format!("strain-{step}"), &[128, 8, 6], strain);
        strain["at"] = "point".into();
        strain["components"] = json!(SYMMETRIC);
        run.index["steps"][step as usize - 1]["fields"]["strain"] = strain;
    }
    (run, block)
}

fn force(block: &Block, length: Option<&str>) -> Value {
    let nodes = block.nodes_where(|[x, ..]| x == 0.);
    let mut question =
        json!({"analysis": {"kind": "node_force"}, "set": {"nodes": nodes}, "given": {}});
    if let Some(unit) = length {
        question["given"]["length_unit"] = unit.into();
    }
    question
}

fn energies(length: &str, modulus: f64) -> Value {
    json!({"analysis": {"kind": "energies", "starts_unloaded": true}, "given": {
        "length_unit": length,
        "materials": [{"law": "elastic", "youngs_modulus": modulus, "modulus_unit": "GPa",
            "poissons_ratio": RATIO}]}})
}

const OPEN: &str = "is from you, and Studio could not check it";

#[test]
fn a_length_unit_that_the_strain_excludes_gives_no_numbers() {
    let (run, block) = bent(PLAIN);
    let table = run.ask(force(&block, Some("mm"))).unwrap();
    assert!(table.says("The strain of the run fits the units of length"));
    assert!(!table.says(OPEN));
    for question in [force(&block, Some("m")), energies("m", 210.)] {
        let problem = run.ask(question).unwrap_err();
        let wanted = "the strain of the run fits a mesh in mm, not a mesh in m";
        assert!(problem.contains(wanted), "{problem}");
    }
    // The displacement is the one that the user can change.
    let mut question = force(&block, None);
    let mut run = run;
    run.index["mesh"]["length_unit"] = "mm".into();
    question["given"]["fields"] = json!({"displacement": {"name": "displacement", "unit": "m"}});
    let problem = run.ask(question).unwrap_err();
    assert!(
        problem.contains("fits a displacement in mm, not"),
        "{problem}"
    );
    // Both are of the run, so both can be corrected.
    run.index["mesh"]["length_unit"] = "m".into();
    let problem = run.ask(force(&block, None)).unwrap_err();
    assert!(
        problem.contains("a mesh in mm, or a displacement in m,"),
        "{problem}"
    );
    let corrections = run.facts(force(&block, None)).corrections;
    let labels: Vec<_> = corrections.iter().map(|ask| ask.label.as_str()).collect();
    assert!(labels.contains(&"What is the unit of length of the mesh really?"));
    assert!(run.ask(force(&block, Some("mm"))).is_ok());
}

#[test]
fn a_length_unit_that_nothing_checks_is_named() {
    let says = |change: &dyn Fn(&mut Run), why: &str| {
        let (mut run, block) = bent(PLAIN);
        change(&mut run);
        let table = run.ask(force(&block, Some("m"))).unwrap();
        let found = table
            .reasons
            .iter()
            .any(|one| one.contains(OPEN) && one.contains(why));
        assert!(found, "{why}: {:?}", table.reasons);
    };
    says(
        &|run| {
            run.change("displacement", "unit", Value::Null);
        },
        "the displacement has no unit",
    );
    says(
        &|run| {
            run.change("strain", "quantity", "other".into());
        },
        "the run has no strain",
    );
    says(
        &|run| {
            run.change("displacement", "quantity", "velocity".into());
        },
        "names no displacement",
    );
    // The unit is that of the run.
    let (mut run, block) = bent(PLAIN);
    run.index["mesh"]["length_unit"] = "mm".into();
    run.change("strain", "quantity", "other".into());
    assert!(!run.ask(force(&block, None)).unwrap().says(OPEN));
}

#[test]
fn a_right_unit_is_not_refused_when_the_strain_is_another_one() {
    // The body has turned, so the small strain of the displacement is far from the stored one.
    let (run, block) = bent(Stored {
        turned: 1.,
        ..PLAIN
    });
    assert!(run
        .ask(force(&block, Some("mm")))
        .unwrap()
        .says("fits the units of length"));
    assert!(run
        .ask(force(&block, Some("m")))
        .unwrap_err()
        .contains("a mesh in mm"));
    for times in [0., 0.4, 30.] {
        let (run, block) = bent(Stored { times, ..PLAIN });
        let table = run.ask(force(&block, Some("mm"))).unwrap();
        assert!(
            table.says("does not follow from the displacement"),
            "{times}"
        );
    }
    // It can be in percent.
    let (mut run, block) = bent(Stored {
        times: 100.,
        ..PLAIN
    });
    let table = run.ask(force(&block, Some("mm"))).unwrap();
    assert!(table.says("It is in percent, or") && table.status == Status::Unchecked);
    let table = run.ask(energies("mm", 210.)).unwrap();
    assert!(!table.says("It would with"));
    run.change("strain", "unit", "%".into());
    assert!(run.ask(force(&block, Some("mm"))).unwrap().says(OPEN));
}

#[test]
fn constants_that_do_not_fit_are_named_with_those_that_would() {
    let (run, _) = bent(PLAIN);
    let table = run.ask(energies("mm", 210.)).unwrap();
    assert_eq!(table.status("elastic_energy"), Status::Computed);
    assert!(!table.says("does not follow from the strain"));
    for modulus in [70., 700.] {
        let table = run.ask(energies("mm", modulus)).unwrap();
        let hint = format!("ratio of {modulus} GPa and 0.3. It would with 210 GPa and 0.3.");
        assert!(
            table.reasons.iter().any(|why| why.contains(&hint)),
            "{:?}",
            table.reasons
        );
        for key in ["elastic_energy", "not_recoverable"] {
            assert_eq!(table.status(key), Status::NotBalanced);
        }
        assert_eq!(table.status("internal_work"), Status::Estimate);
    }
}

#[test]
fn stored_energy_above_the_work_is_not_balanced_without_a_strain_too() {
    let (mut run, _) = bent(PLAIN);
    run.change("strain", "quantity", "other".into());
    let table = run.ask(energies("mm", 70.)).unwrap();
    assert!(table.of("not_recoverable")[1] < 0.);
    for key in ["elastic_energy", "not_recoverable"] {
        assert_eq!(table.status(key), Status::NotBalanced);
    }
    let why = "grows by more than the internal work, first in step 0";
    assert!(table
        .reasons
        .iter()
        .any(|one| one.contains(why) && one.contains("thermal strain")));
    let table = run.ask(energies("mm", 210.)).unwrap();
    assert_eq!(table.status("not_recoverable"), Status::Estimate);
}

#[test]
fn stress_before_the_first_step_gives_no_other_constants() {
    let (run, _) = bent(Stored {
        prestress: 100.,
        ..PLAIN
    });
    let table = run.ask(energies("mm", 210.)).unwrap();
    assert!(table.says("nor clearly with others") && !table.says("It would with"));
    assert!(table.says("stress before the first step"));
}

#[test]
fn only_points_that_never_yielded_count() {
    let (mut run, block) = bent(PLAIN);
    let yields = |[_, y, _]: Vector| y > 5.;
    for step in 0..2 {
        // Where it has yielded the stress is lower.
        let bend = LARGEST * f64::from(step + 1) / 2. / 10.;
        let stress = block.at_points(8, |x| {
            let part = if yields(x) { 0.3 } else { 1. };
            vec![part * MODULUS * bend * x[1], 0., 0., 0., 0., 0.]
        });
        run.floats(&format!("stress-{step}"), &[128, 8, 6], stress);
        let plastic = block.at_points(8, |x| vec![if yields(x) { 0.01 } else { 0. }]);
        let mut plastic = run.floats(&format!("plastic-{step}"), &[128, 8], plastic);
        plastic["at"] = "point".into();
        plastic["quantity"] = "equivalent_plastic_strain".into();
        run.index["steps"][step as usize]["fields"]["plastic"] = plastic;
    }
    let ask = |run: &Run, modulus| {
        let mut question = energies("mm", modulus);
        question["given"]["materials"][0]["law"] = "von_mises".into();
        question["given"]["materials"][0]["has_kinematic_hardening"] = false.into();
        run.ask(question).unwrap()
    };
    assert!(!ask(&run, 210.).says("does not follow from the strain"));
    assert!(ask(&run, 100.).says("It would with 210 GPa and 0.3."));
    // Nobody says which points have yielded.
    run.change("plastic", "quantity", "other".into());
    assert!(!ask(&run, 210.).says("does not follow from the strain"));
}

/// Six numbers at a place.
type At<'a> = Box<dyn Fn(Vector) -> [f64; 6] + 'a>;

/// What a run stores in a step.
struct Saved<'a> {
    moved: Box<dyn Fn(Vector) -> Vector + 'a>,
    stress: At<'a>,
    strain: At<'a>,
}

/// In mm and MPa, all named.
fn saved(block: &Block, steps: &[Saved]) -> Run {
    let mut run = Run::new(block, "static");
    run.index["mesh"]["length_unit"] = "mm".into();
    for (n, step) in steps.iter().enumerate() {
        let of = |values: &At| block.at_points(8, |x| values(x).to_vec());
        run.step().field("stress", "MPa", of(&step.stress)).field(
            "displacement",
            "mm",
            block.at_nodes(&step.moved),
        );
        let shape = [block.elements.len(), 8, 6];
        let mut strain = run.floats(&format!("strain-{n}"), &shape, of(&step.strain));
        strain["at"] = "point".into();
        strain["components"] = json!(SYMMETRIC);
        run.index["steps"][n]["fields"]["strain"] = strain;
    }
    run
}

fn bar() -> Block {
    Block::new(12, [16, 4, 2], [40., 10., 4.])
}

/// A bar that is pulled or pressed along itself, and turned about z.
fn pulled<'a>(strain: f64, angle: f64) -> Saved<'a> {
    let (sine, cosine) = angle.sin_cos();
    let stress = MODULUS * strain;
    let across = -RATIO * strain;
    Saved {
        moved: Box::new(move |[x, y, z]| {
            let [a, b, c] = [x * (1. + strain), y * (1. + across), z * (1. + across)];
            [cosine * a - sine * b - x, sine * a + cosine * b - y, c - z]
        }),
        stress: Box::new(move |_| {
            let (xx, yy) = (stress * cosine * cosine, stress * sine * sine);
            [xx, yy, 0., stress * sine * cosine, 0., 0.]
        }),
        strain: Box::new(move |_| {
            let green = |x: f64| x + x * x / 2.;
            [green(strain), green(across), green(across), 0., 0., 0.]
        }),
    }
}

#[test]
fn a_rotation_does_not_make_the_stored_energy_wrong() {
    let ask = |angle: f64, count: usize, modulus: f64| {
        let part = |n: usize| (n + 1) as f64 / count as f64;
        let steps = (0..count).map(|n| pulled(-0.8e-3 * part(n), angle * part(n)));
        let mut run = saved(&bar(), &steps.collect::<Vec<_>>());
        run.change("stress", "measure", "Cauchy".into());
        run.ask(energies("mm", modulus)).unwrap()
    };
    let wanted = 0.5 * MODULUS * 0.64e-6 * 1.6;
    for (angle, count) in [(0.1, 1), (0.1, 2), (0.5, 1), (0.5, 2), (0.5, 3), (0.5, 10)] {
        let table = ask(angle, count, 210.);
        let stored = *table.of("elastic_energy").last().unwrap();
        near(&[stored], &[wanted], 1e-2);
        assert_eq!(table.status("elastic_energy"), Status::Computed);
        assert_eq!(table.status("not_recoverable"), Status::NotBalanced);
        assert!(table.says("The body turns or deforms a lot"));
    }
    // Without a rotation one step is enough to see a wrong constant.
    let table = ask(0., 1, 70.);
    assert_eq!(table.status("elastic_energy"), Status::NotBalanced);
    assert!(!table.says("The body turns"));
}

#[test]
fn one_place_with_less_strain_does_not_hide_stress_from_before() {
    for before in [20., 30.] {
        let strain = |[x, y, z]: Vector| match x < 2.5 && y < 2.5 && z < 2. {
            true => 0.4e-3,
            false => 1e-3,
        };
        let step = Saved {
            stress: Box::new(move |x| [MODULUS * strain(x) + before, 0., 0., 0., 0., 0.]),
            strain: Box::new(move |x| {
                let across = -RATIO * strain(x);
                [strain(x), across, across, 0., 0., 0.]
            }),
            ..pulled(1e-3, 0.)
        };
        let table = saved(&bar(), &[step]).ask(energies("mm", 210.)).unwrap();
        assert!(table.says("nor clearly with others") && !table.says("It would with"));
        assert_eq!(table.status("elastic_energy"), Status::Computed);
    }
}

#[test]
fn a_strain_that_was_added_up_does_not_make_a_unit_wrong() {
    let block = bar();
    let steps = (1..20).map(|n| {
        let own = 1e-5 * f64::from(n);
        Saved {
            // The sum over all steps up to this one.
            strain: pulled(own * f64::from(n + 1) / 2., 0.).strain,
            ..pulled(own, 0.)
        }
    });
    let run = saved(&block, &steps.collect::<Vec<_>>());
    assert!(run.ask(force(&block, None)).is_ok());
    for unit in ["mm", "cm"] {
        for steps in [json!(null), json!([18])] {
            let mut question = force(&block, Some(unit));
            question["steps"] = steps;
            let table = run.ask(question).unwrap();
            assert!(table.says("in the same way in all steps"), "{unit}");
        }
    }
}

#[test]
fn a_strain_of_a_hundred_times_is_told_when_the_run_names_the_units_too() {
    let block = bar();
    let step = Saved {
        strain: Box::new(|_| [0.1, -0.03, -0.03, 0., 0., 0.]),
        ..pulled(1e-3, 0.)
    };
    let table = saved(&block, &[step]).ask(force(&block, None)).unwrap();
    assert!(table.status == Status::Unchecked && table.says("It is in percent, or"));
}

#[test]
fn an_unnamed_shear_does_not_hide_a_wrong_constant() {
    // Twisted about x. `times` is 2 for a shear that is the change of the angle.
    let twisted = |times: f64| {
        let twist = 1e-4;
        let shear = move |[_, y, z]: Vector| [-0.5 * twist * z, 0.5 * twist * y];
        let step = Saved {
            moved: Box::new(move |[x, y, z]| [0., -twist * x * z, twist * x * y]),
            stress: Box::new(move |x| {
                let [xy, xz] = shear(x).map(|e| MODULUS / (1. + RATIO) * e);
                [0., 0., 0., xy, xz, 0.]
            }),
            strain: Box::new(move |x| {
                let [xy, xz] = shear(x).map(|e| times * e);
                [0., 0., 0., xy, xz, 0.]
            }),
        };
        saved(&bar(), &[step])
    };
    let wrong = "does not follow from the strain";
    let unknown = "does not say whether its shear strain";
    for times in [1., 2.] {
        let mut run = twisted(times);
        for (modulus, is_wrong) in [(210., false), (420., true), (105., true)] {
            let table = run.ask(energies("mm", modulus)).unwrap();
            assert_eq!(table.says(wrong), is_wrong, "{times} {modulus}");
            assert!(!table.says(unknown));
        }
        // Without the displacement both can be meant.
        run.change("displacement", "quantity", "velocity".into());
        let modulus = if times == 1. { 420. } else { 105. };
        for modulus in [210., modulus] {
            assert!(run.ask(energies("mm", modulus)).unwrap().says(unknown));
        }
    }
}

#[test]
fn regions_with_the_same_wrong_constants_share_a_sentence() {
    let (mut run, _) = bent(PLAIN);
    let material = |region: i32| {
        json!({"region": region, "law": "elastic", "youngs_modulus": 70., "modulus_unit": "GPa",
            "poissons_ratio": RATIO})
    };
    run.regions((0..128).collect(), (0..128).map(material).collect());
    let question = json!({"analysis": {"kind": "energies", "starts_unloaded": true},
        "given": {"length_unit": "mm"}});
    let table = run.ask(question).unwrap();
    let all = table.reasons.iter();
    let all: Vec<_> = all.filter(|why| why.contains("It would with")).collect();
    assert_eq!(all.len(), 1);
    assert!(all[0].contains("of region 0, region 1, region 2 and 125 more regions does not"));
}

#[test]
fn stored_energy_above_the_work_names_its_region() {
    let (mut run, block) = bent(PLAIN);
    run.change("strain", "quantity", "other".into());
    let right = block.elements_where(|[x, ..]| x > 20.);
    let regions = (0..128).map(|n| if right.contains(&n) { 2 } else { 1 });
    let material = |region: i32, modulus: f64| {
        json!({"region": region, "law": "elastic", "youngs_modulus": modulus,
            "modulus_unit": "GPa", "poissons_ratio": RATIO})
    };
    run.regions(
        regions.collect(),
        json!([material(1, 210.), material(2, 70.)]),
    );
    let question = json!({"analysis": {"kind": "energies", "starts_unloaded": true,
        "by_region": true}, "given": {"length_unit": "mm"}});
    let table = run.ask(question).unwrap();
    assert!(table.says("Stored energy of region 2 grows by more"));
    assert!(!table.says("Stored energy of region 1"));
    assert_eq!(table.status("elastic_energy_region_1"), Status::Computed);
    assert_eq!(table.status("elastic_energy_region_2"), Status::NotBalanced);
}
