use super::*;

const MODULUS: f64 = 200.;
const RATIO: f64 = 0.25;

fn steel() -> Value {
    json!([{"density": 3.0, "density_unit": "kg/m^3", "youngs_modulus": MODULUS,
        "poissons_ratio": RATIO, "modulus_unit": "Pa", "law": "von_mises"}])
}

fn energies(steps: impl IntoIterator<Item = u64>) -> Value {
    let steps: Vec<u64> = steps.into_iter().collect();
    json!({"analysis": {"kind": "energies", "starts_unloaded": true}, "steps": steps})
}

/// A bar of 2 x 1 x 1 under a stress along x. In each step: stress, strain and plastic strain.
fn pulled_bar(kind: u8, points: usize, steps: &[[f64; 3]]) -> (Run, Block) {
    let block = Block::new(kind, [10, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = steel();
    for [stress, strain, plastic] in steps {
        let across = -RATIO * stress / MODULUS - 0.5 * plastic;
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(points, |_| vec![*stress, 0., 0., 0., 0., 0.]),
            )
            .field(
                "displacement",
                "m",
                block.at_nodes(|[x, y, z]| [strain * x, across * y, across * z]),
            )
            .field(
                "equivalent_plastic_strain",
                "1",
                block.at_points(points, |_| vec![*plastic]),
            );
    }
    (run, block)
}

#[test]
fn an_elastic_bar_stores_the_work_of_its_load() {
    for (kind, points) in KINDS {
        let (run, block) = pulled_bar(kind, points, &[[10., 0.05, 0.], [0., 0., 0.]]);
        let mut question = energies([0, 1]);
        question["set"] = json!({"nodes": block.nodes_where(|[x, ..]| x == 2.)});
        let table = run.ask(question).unwrap();
        // Half of stress times strain times volume; then the load goes back to zero.
        for key in ["elastic_energy", "internal_work", "external_work"] {
            let found = table.of(key);
            near(&found, &[0.5, 0.], 1e-12);
            assert_eq!(table.column(key).unit.as_deref(), Some("J"));
        }
        let small = ["plastic_work", "not_recoverable", "balance"];
        assert!(small
            .iter()
            .all(|key| table.of(key).iter().all(|x| x.abs() < 1e-12)));
        assert_eq!(table.status("internal_work"), Status::Estimate);
        assert_eq!(table.status("elastic_energy"), Status::Computed);
        assert!(table.says("nodes without a load keep nearly no force"));
        assert!(table.says("The run is static, so it has no kinetic energy"));
    }
}

#[test]
fn a_general_stress_stores_half_of_stress_times_strain() {
    let stress = [3., -2., 5., 1.5, -0.7, 0.4];
    let trace = 6.;
    let strain = |i: usize| match i {
        0..3 => ((1. + RATIO) * stress[i] - RATIO * trace) / MODULUS,
        _ => (1. + RATIO) * stress[i] / MODULUS,
    };
    let twice: f64 = (0..6)
        .map(|i| if i < 3 { 1. } else { 2. } * stress[i] * strain(i))
        .sum();
    let block = Block::new(12, [2; 3], [1.; 3]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = steel();
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| stress.to_vec()));
    let table = run.ask(energies([0])).unwrap();
    near(&table.of("elastic_energy"), &[0.5 * twice], 1e-12);
    // The modulus in another unit.
    run.index["mesh"]["materials"][0]["modulus_unit"] = "kPa".into();
    run.index["mesh"]["materials"][0]["youngs_modulus"] = json!(0.2);
    let table = run.ask(energies([0])).unwrap();
    near(&table.of("elastic_energy"), &[0.5 * twice], 1e-12);
    assert!(table.says("No internal work"));
}

/// Yields at 10 and hardens with 50 for each plastic strain, then unloads.
const PLASTIC: [[f64; 3]; 4] = [
    [10., 0.05, 0.],
    [12.5, 0.1125, 0.05],
    [15., 0.175, 0.1],
    [0., 0.1, 0.1],
];

#[test]
fn a_plastic_bar_keeps_what_it_does_not_give_back() {
    let (run, _) = pulled_bar(12, 8, &PLASTIC);
    let table = run.ask(energies(0..4)).unwrap();
    // Twice the areas under the curves, because the volume is 2.
    near(
        &table.of("plastic_work"),
        &[0., 2. * 0.5625, 2.5, 2.5],
        1e-12,
    );
    near(
        &table.of("elastic_energy"),
        &[0.5, 0.78125, 1.125, 0.],
        1e-12,
    );
    near(
        &table.of("internal_work"),
        &[0.5, 1.90625, 3.625, 2.5],
        1e-12,
    );
    near(&table.of("not_recoverable"), &[0., 1.125, 2.5, 2.5], 1e-12);
    // Without the first step the yielding is not seen; without the third the unloading is wrong.
    let apart = table.of("internal_work_change");
    assert!(apart[0].is_nan());
    let without_first: f64 = 12.5 * 0.1125;
    near(&apart[1..2], &[(1.90625 - without_first).abs()], 1e-10);
    let without_third: f64 = without_first + 12.5 * (0.1 - 0.1125);
    near(&apart[3..], &[(2.5 - without_third).abs()], 1e-10);

    // Work counts from the first step that is asked for, when the start is not known to be unloaded.
    let mut question = energies(1..4);
    question["analysis"]["starts_unloaded"] = false.into();
    let table = run.ask(question).unwrap();
    near(
        &table.of("internal_work"),
        &[0., 3.625 - 1.90625, 2.5 - 1.90625],
        1e-12,
    );
    near(&table.of("not_recoverable"), &[0., 1.375, 1.375], 1e-12);
    assert!(table.says("Work counts from step 1"));
}

#[test]
fn a_large_stretch_does_the_work_of_the_deformed_body() {
    // Without a change of volume, and with the stress as modulus times the logarithm of the stretch.
    let block = Block::new(25, [2, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = steel();
    let logarithm = |step: usize| 0.01 * (step + 1) as f64;
    for step in 0..50 {
        let long = logarithm(step).exp();
        let thin = long.sqrt().recip();
        let stress = MODULUS * logarithm(step);
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(8, |_| vec![0., stress, 0., 0., 0., 0.]),
            )
            // Turned, so that the bar lies along y.
            .field(
                "displacement",
                "m",
                block.at_nodes(|[x, y, z]| [-thin * y - x, long * x - y, thin * z - z]),
            );
    }
    run.change("stress", "measure", "Cauchy".into());
    // The rotation comes before the first step, so work counts from there.
    let mut question = energies(0..50);
    question["analysis"]["starts_unloaded"] = false.into();
    let table = run.ask(question).unwrap();
    let stored = |step: usize| MODULUS * logarithm(step).powi(2);
    near(&table.of("elastic_energy")[49..], &[stored(49)], 1e-12);
    assert!(table.says("small elastic strain. This strain is up to"));
    near(
        &table.of("internal_work")[49..],
        &[stored(49) - stored(0)],
        1e-4,
    );
    let apart = table.of("internal_work_change")[48];
    assert!(apart > 0. && apart < 1e-3 * stored(48), "{apart}");
}

#[test]
fn a_body_that_moves_without_turning_has_half_of_mass_times_speed_squared() {
    for (kind, points) in KINDS {
        let block = Block::new(kind, [2; 3], [1.; 3]);
        let block = block.moved(|[x, y, z]| [x * (1. + 0.4 * y), y, z + 0.2 * x * x]);
        let mut run = Run::new(&block, "dynamic");
        run.index["mesh"]["materials"] = steel();
        run.step()
            .field("velocity", "mm/s", block.at_nodes(|_| [1e3, -2e3, 2e3]))
            .field("stress", "Pa", block.at_points(points, |_| vec![0.; 6]));
        let table = run.ask(energies([0])).unwrap();
        assert_eq!(table.says("The masses of the wedges"), kind == 13);
        // The volume of the block is 1.2.
        near(&table.of("kinetic_energy"), &[0.5 * 3. * 1.2 * 9.], 1e-10);
    }
}

#[test]
fn a_body_that_turns_has_the_energy_of_its_nodes() {
    let block = Block::new(12, [4; 3], [1.; 3]);
    let mut run = Run::new(&block, "dynamic");
    run.index["mesh"]["materials"] = steel();
    run.step().field(
        "velocity",
        "m/s",
        block.at_nodes(|[x, y, _]| [-2. * y, 2. * x, 0.]),
    );
    // A node on the outside belongs to half as many elements for each face that it lies in.
    let share = |x: f64| if x == 0. || x == 1. { 0.125 } else { 0.25 };
    let wanted: f64 = (block.places.iter())
        .map(|[x, y, z]| 0.5 * 3. * share(*x) * share(*y) * share(*z) * 4. * (x * x + y * y))
        .sum();
    let found = run.ask(energies([0])).unwrap().of("kinetic_energy");
    near(&found, &[wanted], 1e-12);
    // The body itself has 4; lumping puts a little more of the mass outside.
    assert!(found[0] > 4. && found[0] < 4.2, "{found:?}");
}

/// Computed with numpy from the shape functions, apart from this code.
#[test]
fn the_mass_of_a_curved_element_is_shared_as_in_another_program() {
    let block = Block::new(25, [1; 3], [1.; 3]);
    let block = block.moved(|[x, y, z]| [x * (1. + 0.5 * y), y, z + 0.2 * x * x]);
    let mut run = Run::new(&block, "dynamic");
    run.index["mesh"]["materials"] = steel();
    let speed = |[x, y, z]: Vector| [y, z * z - x, 3. * x * y];
    run.step().field("velocity", "m/s", block.at_nodes(speed));
    let found = run.ask(energies([0])).unwrap().of("kinetic_energy");
    near(&found, &[8.920793346774195], 1e-12);
}

#[test]
fn a_push_becomes_kinetic_energy() {
    // The same acceleration everywhere, from a force at the end of the bar.
    let block = Block::new(12, [4, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "dynamic");
    run.index["mesh"]["materials"] = steel();
    for step in 0..4 {
        let time = 0.1 * f64::from(step);
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(8, |[x, ..]| vec![15. * x, 0., 0., 0., 0., 0.]),
            )
            .field(
                "displacement",
                "m",
                block.at_nodes(|_| [2.5 * time * time, 0., 0.]),
            )
            .field("velocity", "m/s", block.at_nodes(|_| [5. * time, 0., 0.]))
            .field("acceleration", "m/s^2", block.at_nodes(|_| [5., 0., 0.]));
    }
    let mut question = energies(0..4);
    question["analysis"]["starts_unloaded"] = false.into();
    question["set"] = json!({"nodes": block.nodes_where(|[x, ..]| x == 2.)});
    let table = run.ask(question).unwrap();
    let wanted = [0., 0.75, 3., 6.75];
    near(&table.of("kinetic_energy"), &wanted, 1e-12);
    near(&table.of("external_work"), &wanted, 1e-12);
    assert!(table.of("balance").iter().all(|x| x.abs() < 1e-12));
    assert!(table.of("internal_work").iter().all(|x| x.abs() < 1e-12));
}

#[test]
fn each_region_has_its_own_material() {
    let block = Block::new(12, [4, 1, 1], [4., 1., 1.]);
    let mut run = Run::new(&block, "dynamic");
    run.regions(
        vec![7, 7, 7, -2],
        json!([{"region": -2, "density": 2.0, "density_unit": "g/cm^3", "youngs_modulus": 0.1,
                "modulus_unit": "kPa", "poissons_ratio": 0.0, "law": "elastic"},
            {"region": 7, "density": 5.0, "density_unit": "kg/m^3", "youngs_modulus": 50.0,
                "modulus_unit": "Pa", "poissons_ratio": 0.3, "law": "elastic"}]),
    );
    run.step()
        .field(
            "stress",
            "Pa",
            block.at_points(8, |_| vec![10., 0., 0., 0., 0., 0.]),
        )
        .field("velocity", "m/s", block.at_nodes(|_| [0., 2., 0.]));
    let mut question = energies([0]);
    question["analysis"]["by_region"] = true.into();
    let table = run.ask(question.clone()).unwrap();
    near(&table.of("elastic_energy_region_7"), &[3.], 1e-12);
    near(&table.of("elastic_energy_region_-2"), &[0.5], 1e-12);
    near(&table.of("elastic_energy"), &[3.5], 1e-12);
    near(&table.of("kinetic_energy_region_7"), &[30.], 1e-12);
    near(&table.of("kinetic_energy_region_-2"), &[4000.], 1e-12);
    // Only some elements, and then only their materials matter.
    run.index["mesh"]["materials"] = json!([run.index["mesh"]["materials"][1]]);
    assert!(run
        .ask(question.clone())
        .unwrap_err()
        .contains("region -2 is not known"));
    question["set"] = json!({"elements": [2, 0]});
    let table = run.ask(question).unwrap();
    near(&table.of("elastic_energy"), &[2.], 1e-12);
    near(&table.of("kinetic_energy"), &[20.], 1e-12);
}

#[test]
fn eroded_elements_lose_mass_and_energy() {
    let (mut run, _) = pulled_bar(12, 8, &[[10., 0.05, 0.], [10., 0.05, 0.]]);
    let block = Block::new(12, [10, 1, 1], [2., 1., 1.]);
    run.index["analysis"] = "dynamic".into();
    for step in run.index["steps"].as_array_mut().unwrap() {
        step["fields"]
            .as_object_mut()
            .unwrap()
            .remove("displacement");
    }
    run.erode((0..10).map(|n| n == 4).collect());
    let velocity = run.floats("v", &[44, 3], block.at_nodes(|_| [1., 0., 0.]));
    for step in run.index["steps"].as_array_mut().unwrap() {
        let mut field = velocity.clone();
        field["at"] = "node".into();
        field["quantity"] = "velocity".into();
        step["fields"]["velocity"] = field;
    }
    let table = run.ask(energies([0, 1])).unwrap();
    near(&table.of("elastic_energy"), &[0.5, 0.45], 1e-12);
    near(&table.of("kinetic_energy"), &[3., 2.7], 1e-12);
    assert_eq!(table.column("kinetic_energy").unit, None);
    assert!(table.says("velocity"));
    assert!(table.says("Up to 1 elements are eroded"));
}

#[test]
fn stored_energy_is_refused_where_the_stress_does_not_tell_it() {
    let (mut run, _) = pulled_bar(12, 8, &PLASTIC);
    let missing = |run: &Run, key: &str| {
        let all = run.possible();
        let found = all.into_iter().find(|found| found.key == key).unwrap();
        found.missing.join(" ")
    };
    assert_eq!(missing(&run, "elastic_energy"), "");
    assert_eq!(missing(&run, "plastic_work"), "");
    for (key, value, words) in [
        ("has_equation_of_state", json!(true), "equation of state"),
        ("has_damage", json!(true), "damage"),
        ("is_anisotropic", json!(true), "not isotropic"),
        ("is_variable", json!(true), "vary"),
        ("law", json!("hyperelastic"), "hyperelastic"),
        ("law", json!("porous"), "does not know well enough"),
        ("law", Value::Null, "does not name its law"),
        ("poissons_ratio", Value::Null, "not both known"),
    ] {
        run.index["mesh"]["materials"] = steel();
        run.index["mesh"]["materials"][0][key] = value;
        let reason = missing(&run, "elastic_energy");
        assert!(reason.contains(words), "{reason}");
        let table = run.ask(energies(0..4)).unwrap();
        assert!(!table.has("elastic_energy"));
        assert!(table.says(words));
        // Work still follows from the forces.
        near(&table.of("internal_work")[3..], &[2.5], 1e-12);
    }
    for law in ["porous", "hill", "hyperelastic", "other"] {
        run.index["mesh"]["materials"][0]["law"] = law.into();
        assert!(missing(&run, "plastic_work").contains("von Mises only"));
    }
    run.index["mesh"]["cells"][0]["formulation"] = json!({"f_bar": true});
    assert!(missing(&run, "internal_work").contains("F-bar"));
    assert!(missing(&run, "external_work").contains("F-bar"));
    assert!(missing(&run, "kinetic_energy").contains("static"));
}

#[test]
fn elements_with_hourglass_control_take_their_mass_from_their_middle() {
    let block = Block::new(12, [1; 3], [1.; 3]);
    let block = block.moved(|[x, y, z]| [x * (1. + y), y, z * (1. + y)]);
    let mut run = Run::new(&block, "dynamic");
    run.index["mesh"]["materials"] = steel();
    run.step()
        .field("velocity", "m/s", block.at_nodes(|_| [1., 0., 0.]));
    // The determinant is the square of 1 + y.
    near(
        &run.ask(energies([0])).unwrap().of("kinetic_energy"),
        &[1.5 * 7. / 3.],
        1e-12,
    );
    run.index["mesh"]["cells"][0]["formulation"] = json!({"hourglass_control": true});
    near(
        &run.ask(energies([0])).unwrap().of("kinetic_energy"),
        &[1.5 * 2.25],
        1e-12,
    );
}

#[test]
fn threads_do_not_change_the_last_digit() {
    let block = Block::new(12, [30, 10, 10], [3., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = steel();
    for step in 0..3 {
        let size = f64::from(step) + 0.3;
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(8, |[x, y, z]| {
                    vec![size * x.sin(), y.cos(), z, x * y, y * z, size]
                }),
            )
            .field(
                "displacement",
                "m",
                block.at_nodes(|[x, y, z]| [size * y * y, x * z, size * z]),
            );
    }
    let results = run.open();
    let numbers = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
        let question = read(energies(0..3));
        let table = pool
            .build()
            .unwrap()
            .install(|| ask(&results, &question))
            .unwrap();
        ["internal_work", "elastic_energy"].map(|key| {
            table
                .of(key)
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(numbers(1), numbers(3));
}

#[test]
fn every_step_of_the_work_is_checked() {
    let block = Block::new(12, [12, 3, 3], [6., 1., 1.]);
    let right = |[x, y, _]: Vector| {
        vec![
            (x - 6.) * (y - 0.5),
            0.,
            0.,
            0.5 * (0.25 - (y - 0.5) * (y - 0.5)),
            0.,
            0.,
        ]
    };
    let wrong = |[x, y, _]: Vector| vec![x * y, 0., 0., 0., 0., 0.];
    let mut run = Run::new(&block, "static");
    for step in 0..3 {
        let stress = match step {
            1 => block.at_points(8, wrong),
            _ => block.at_points(8, right),
        };
        let size = f64::from(step);
        run.step().field("stress", "Pa", stress).field(
            "displacement",
            "m",
            block.at_nodes(|[x, y, _]| [size * x * y, 0., 0.]),
        );
    }
    let table = run.ask(energies([0, 1, 2])).unwrap();
    assert_eq!(table.status("internal_work"), Status::NotBalanced);
    assert!(table.says("This is so in step 1."));
    let table = run.ask(energies([0, 2])).unwrap();
    assert_eq!(table.status("internal_work"), Status::Estimate);
    assert!(table.says("Checked"));
    // The other elements hold the chosen ones.
    let mut question = energies([0, 2]);
    question["set"] = json!({"elements": [0, 1, 2]});
    let part = run.ask(question).unwrap();
    assert!(part.says("Checked"));
    // The integral of stress times strain over x < 1.5, y < 1/3, z < 1/3.
    near(&part.of("internal_work")[1..], &[7. / 72.], 1e-12);
    // Without accelerations a dynamic run allows no check.
    run.index["analysis"] = "dynamic".into();
    let table = run.ask(energies([0, 1, 2])).unwrap();
    assert_eq!(table.status("internal_work"), Status::Unchecked);
    assert!(table.reasons[0].contains("could not be checked"));
    assert!(table.says("It could not be checked") && !table.says("Checked"));
    assert!(table.says("F-bar"));
}

#[test]
fn the_way_of_a_part_that_breaks_off_is_no_work() {
    let block = Block::new(12, [3, 1, 1], [3., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = steel();
    for (apart, is_gone) in [(0., false), (1e-3, false), (0.5, true), (0.9, true)] {
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(8, |_| vec![100., 0., 0., 0., 0., 0.]),
            )
            .field(
                "equivalent_plastic_strain",
                "1",
                block.at_points(8, |_| vec![10. * apart]),
            )
            .field(
                "displacement",
                "m",
                block.at_nodes(|[x, ..]| [if x > 1.5 { apart } else { 0. }, 0., 0.]),
            )
            .erode(vec![false, is_gone, false]);
    }
    let mut question = energies(0..4);
    question["analysis"]["starts_unloaded"] = false.into();
    question["set"] = json!({"nodes": block.nodes_where(|[x, ..]| x == 2.)});
    let table = run.ask(question).unwrap();
    near(&table.of("internal_work"), &[0., 0.1, 0.1, 0.1], 1e-12);
    let apart = table.of("internal_work_change");
    assert!(apart[2..].iter().all(|x| *x <= 0.1 + 1e-12), "{apart:?}");
    // The third element is still there, and its plastic strain goes on.
    near(
        &table.of("plastic_work"),
        &[0., 3., 3. + 2. * 499., 3. + 2. * 899.],
        1e-12,
    );
    assert!(table.says("the last step that has them and the next"));
}

#[test]
fn a_body_that_flies_has_not_gained_its_speed() {
    let block = Block::new(12, [3, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "dynamic");
    run.index["mesh"]["materials"] = steel();
    for step in 0..3 {
        let way = 5. * f64::from(step);
        run.step()
            .field("stress", "Pa", vec![0.; 6 * 8 * 3])
            .field("displacement", "m", block.at_nodes(|_| [way, 0., 0.]))
            .field("velocity", "m/s", block.at_nodes(|_| [5., 0., 0.]))
            .field("acceleration", "m/s^2", block.at_nodes(|_| [0.; 3]));
    }
    let mut question = energies(0..3);
    question["set"] = json!({"nodes": block.nodes_where(|[x, ..]| x == 0.)});
    let table = run.ask(question).unwrap();
    near(&table.of("kinetic_energy"), &[75.; 3], 1e-12);
    near(&table.of("balance"), &[0.; 3], 1e-12);
    assert!(table.says("The balance counts from step 0"));
}

/// As `a_push_becomes_kinetic_energy`, in units that do not fit together.
#[test]
fn units_of_a_push_are_converted_and_a_missing_one_stays_with_its_columns() {
    let block = Block::new(12, [4, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&Block::new(12, [4, 1, 1], [2e3, 1e3, 1e3]), "dynamic");
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = steel();
    for step in 0..4 {
        let time = 0.1 * f64::from(step);
        run.step()
            .field(
                "stress",
                "kPa",
                block.at_points(8, |[x, ..]| vec![0.015 * x, 0., 0., 0., 0., 0.]),
            )
            .field(
                "displacement",
                "mm",
                block.at_nodes(|_| [2.5e3 * time * time, 0., 0.]),
            )
            .field("velocity", "m/s", block.at_nodes(|_| [5. * time, 0., 0.]))
            .field("acceleration", "mm/s^2", block.at_nodes(|_| [5e3, 0., 0.]));
    }
    let mut question = energies(0..4);
    question["set"] = json!({"nodes": block.nodes_where(|[x, ..]| x == 2.)});
    let wanted = [0., 0.75, 3., 6.75];
    let table = run.ask(question.clone()).unwrap();
    near(&table.of("kinetic_energy"), &wanted, 1e-12);
    near(&table.of("external_work"), &wanted, 1e-12);
    assert!(table.of("balance").iter().all(|x| x.abs() < 1e-12));
    let stored = table.of("elastic_energy");

    run.change("velocity", "unit", Value::Null);
    let table = run.ask(question.clone()).unwrap();
    let unit = |key: &str| table.column(key).unit.as_deref();
    assert_eq!(unit("kinetic_energy"), None);
    assert_eq!(
        (unit("elastic_energy"), unit("external_work")),
        (Some("J"), Some("J"))
    );
    near(&table.of("elastic_energy"), &stored, 1e-12);
    near(&table.of("external_work"), &wanted, 1e-12);
    assert!(!table.has("balance"));
    assert!(table.says("There is no balance") && table.says("velocity"));

    run.change("velocity", "unit", "m/s".into())
        .change("acceleration", "unit", Value::Null);
    let table = run.ask(question.clone()).unwrap();
    assert!(!table.has("external_work"));
    assert!(table.says("No work of the forces on nodes") && table.says("acceleration"));
    near(&table.of("kinetic_energy"), &wanted, 1e-12);

    // A modulus is not taken to have the unit of the stress.
    run.index["mesh"]["materials"][0]["modulus_unit"] = Value::Null;
    let table = run.ask(question.clone()).unwrap();
    assert!(!table.has("elastic_energy") && !table.has("not_recoverable"));
    assert!(table.says("needs the unit of Young's modulus"));
    // Without both units the numbers of the run can fit together.
    run.change("stress", "unit", Value::Null);
    let table = run.ask(question).unwrap();
    assert_eq!(table.column("elastic_energy").unit, None);
    assert!(table.says("not known, for: stress, modulus"));
    assert!(table
        .reasons
        .iter()
        .any(|why| why.contains("Some units are named")));
}

#[test]
fn work_and_masses_that_the_run_has_written_are_converted() {
    let block = Block::new(12, [4, 1, 1], [2., 1., 1.]);
    let count = block.places.len() as f64;
    let mut run = Run::new(&block, "dynamic");
    run.index["mesh"]["materials"] = steel();
    for step in 0..3 {
        let way = f64::from(step);
        run.step()
            .field("stress", "Pa", vec![0.; 6 * 8 * 4])
            .field("internal_force", "kN", block.at_nodes(|_| [0.002, 0., 0.]))
            .field("nodal_mass", "g", vec![500.; count as usize])
            .field("displacement", "m", block.at_nodes(|_| [way, 0., 0.]))
            .field("velocity", "m/s", block.at_nodes(|_| [2., 0., 0.]))
            .field("acceleration", "m/s^2", block.at_nodes(|_| [6., 0., 0.]));
    }
    let mut question = energies(0..3);
    question["set"] = json!({"nodes": block.nodes_where(|[x, ..]| x == 2.)});
    let table = run.ask(question).unwrap();
    near(&table.of("kinetic_energy"), &[count; 3], 1e-12);
    // At each of four nodes 2 N, and 0.5 kg times 6 m/s^2.
    near(&table.of("external_work"), &[0., 20., 40.], 1e-12);
}

#[test]
fn a_law_that_studio_does_not_know_stops_only_what_needs_it() {
    let (mut run, block) = pulled_bar(12, 8, &PLASTIC);
    run.index["analysis"] = "dynamic".into();
    run.field("velocity", "m/s", block.at_nodes(|_| [1., 0., 0.]));
    run.index["mesh"]["materials"][0]["law"] = "johnson_cook".into();
    let mut question = energies([3]);
    question["analysis"]["starts_unloaded"] = false.into();
    let table = run.ask(question.clone()).unwrap();
    near(&table.of("kinetic_energy"), &[3.], 1e-12);
    assert!(table.says("No stored energy") && table.says("johnson_cook"));
    run.index["mesh"]["materials"][0]["poissons_ratio"] = json!(0.5);
    run.index["mesh"]["materials"][0]["law"] = "elastic".into();
    let table = run.ask(question.clone()).unwrap();
    assert!(table.says("Poisson's ratio 0.5"));
    // Only work is left, and it needs two steps.
    run.index["mesh"]["materials"] = json!([{"region": "steel"}]);
    let problem = run.ask(question.clone()).unwrap_err();
    assert!(problem.contains("cannot be read") && problem.contains("steel"));
    assert!(problem.contains("needs two steps"), "{problem}");
    run.index["analysis"] = "quasi_static".into();
    run.index["mesh"]["cells"][0]["formulation"] = json!({"integration": "selective"});
    question["set"] = json!({"nodes": [0]});
    let problem = run.ask(question).unwrap_err();
    assert!(problem.contains("selective"), "{problem}");
    let all = run.possible();
    assert!(all[0]
        .missing
        .iter()
        .any(|reason| reason.contains("quasi_static")));
}

#[test]
fn plastic_work_is_for_isotropic_hardening() {
    let (mut run, _) = pulled_bar(12, 8, &PLASTIC);
    let table = run.ask(energies(0..4)).unwrap();
    assert!(table.says("isotropic hardening"));
    run.index["mesh"]["materials"][0]["has_kinematic_hardening"] = true.into();
    let table = run.ask(energies(0..4)).unwrap();
    assert!(!table.has("plastic_work"));
    assert!(table.says("No plastic work") && table.says("kinematic hardening"));
}

#[test]
fn a_value_that_is_not_a_number_is_named_with_its_step() {
    let (mut run, block) = pulled_bar(12, 8, &PLASTIC);
    let mut stress = block.at_points(8, |_| vec![1., 0., 0., 0., 0., 0.]);
    stress[0] = f64::NAN;
    run.index["steps"][1]["fields"]["stress"]["file"] =
        run.floats("bad", &[10, 8, 6], stress)["file"].clone();
    let table = run.ask(energies(0..4)).unwrap();
    assert!(table.of("internal_work")[3].is_nan());
    assert!(table.says("The stress in step 1 is not a number at 1 integration points"));
    assert!(table.says("Numbers are missing from step 1 on"));
}

#[test]
fn a_table_is_as_good_as_its_worst_column_and_says_why() {
    let (mut run, _) = pulled_bar(12, 8, &PLASTIC);
    let table = run.ask(energies(0..4)).unwrap();
    assert_eq!(table.status, Status::Estimate);
    assert_eq!(table.status("elastic_energy"), Status::Computed);
    assert!(table.reasons.iter().all(|why| table.notes.contains(why)));
    assert!(table.reasons[0].contains("What happens between two of them is not seen"));
    // All steps when none is named.
    let mut question = energies([]);
    question["steps"] = Value::Null;
    assert_eq!(run.ask(question).unwrap(), table);
    // Another shape of the body than the one that the stress belongs to.
    let block = Block::new(12, [12, 3, 3], [6., 1., 1.]);
    run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = steel();
    for _ in 0..2 {
        let stress = block.at_points(8, |[x, y, _]| vec![x * y, 0., 0., 0., 0., 0.]);
        run.step()
            .field("stress", "Pa", stress)
            .field("displacement", "m", block.at_nodes(|x| x));
    }
    let table = run.ask(energies([0, 1])).unwrap();
    assert_eq!(table.status, Status::NotBalanced);
    assert_eq!(table.status("elastic_energy"), Status::Computed);
    assert!(table.reasons[0].contains("Does not balance"));
    // A file names the columns that are better than the table.
    let text = table.csv();
    assert!(text.contains("# status of stored elastic energy (J): computed, not checked"));
    let again = Series::from_csv("e.csv", &text).unwrap();
    assert_eq!(again.status, Status::NotBalanced);
    assert_eq!(again.status("elastic_energy"), Status::FromFile);
    assert!(again
        .notes
        .iter()
        .all(|note| !note.starts_with("status of")));
}

#[test]
fn the_user_adds_constants_to_those_of_the_run() {
    let (mut run, _) = pulled_bar(12, 8, &PLASTIC);
    let wanted = run.ask(energies(0..4)).unwrap();
    let ask = |run: &Run, material: Value| {
        let mut question = energies(0..4);
        question["given"] = json!({"materials": [material]});
        run.ask(question).unwrap()
    };
    // The rest stays that of the run.
    run.index["mesh"]["materials"][0]["poissons_ratio"] = Value::Null;
    let table = ask(&run, json!({"poissons_ratio": RATIO}));
    assert_eq!(table.of("elastic_energy"), wanted.of("elastic_energy"));
    // A number of the user brings its unit, or none.
    let table = ask(
        &run,
        json!({"poissons_ratio": RATIO, "youngs_modulus": 0.2, "modulus_unit": "kPa"}),
    );
    near(
        &table.of("elastic_energy"),
        &wanted.of("elastic_energy"),
        1e-12,
    );
    let table = ask(
        &run,
        json!({"poissons_ratio": RATIO, "youngs_modulus": MODULUS}),
    );
    assert!(!table.has("elastic_energy") && table.says("needs the unit of Young's modulus"));
    // What the run says about damage counts also for a law that the user names.
    run.index["mesh"]["materials"][0]["has_damage"] = true.into();
    let table = ask(&run, json!({"poissons_ratio": RATIO, "law": "elastic"}));
    assert!(!table.has("elastic_energy") && table.says("damage"));
}

#[test]
fn a_user_who_names_the_law_says_how_it_hardens() {
    let (mut run, _) = pulled_bar(12, 8, &PLASTIC);
    run.index["mesh"]["materials"] = Value::Null;
    let mut question = energies(0..4);
    question["given"] = json!({"materials": [{"law": "von_mises"}]});
    let table = run.ask(question.clone()).unwrap();
    assert!(!table.has("plastic_work") && table.says("Nobody has said"));
    let hardening = |facts: &Facts| {
        let mut asks = facts.asks.iter();
        let found = asks.find(|ask| ask.label == "Kinematic hardening");
        found.map(|ask| ask.is_needed)
    };
    assert_eq!(hardening(&run.facts(question.clone())), Some(true));
    question["given"]["materials"][0]["has_kinematic_hardening"] = false.into();
    assert_eq!(hardening(&run.facts(question.clone())), Some(false));
    near(
        &run.ask(question.clone()).unwrap().of("plastic_work")[3..],
        &[2.5],
        1e-12,
    );
    question["given"]["materials"][0]["has_kinematic_hardening"] = true.into();
    assert!(run.ask(question).unwrap().says("has kinematic hardening"));
    // In an index a mark that is left out means no.
    run.index["mesh"]["materials"] = steel();
    assert_eq!(hardening(&run.facts(energies(0..4))), None);
}

#[test]
fn each_question_asks_only_for_what_it_needs() {
    let labels = |run: &Run, question: Value| -> Vec<(String, bool)> {
        let asks = run.facts(question).asks.into_iter();
        asks.map(|ask| (ask.label, ask.is_needed)).collect()
    };
    let is = |found: Vec<(String, bool)>, wanted: &[(&str, bool)]| {
        let found: Vec<_> = found
            .iter()
            .map(|(label, is)| (label.as_str(), *is))
            .collect();
        assert_eq!(found, wanted);
    };
    let (mut run, block) = pulled_bar(12, 8, &PLASTIC);
    run.index["mesh"]["cells"][0]["point_order"] = "hex8-gauss-2x2x2-z-first".into();
    let nodes = json!({"nodes": block.nodes_where(|[x, ..]| x == 2.)});
    let force = json!({"analysis": {"kind": "node_force"}, "set": nodes});
    let plane =
        json!({"analysis": {"kind": "plane_force", "point": [1, 0, 0], "normal": [1, 0, 0]}});
    is(labels(&run, energies([])), &[]);
    is(labels(&run, force.clone()), &[]);

    run.index["analysis"] = Value::Null;
    let analysis = "Is the run static or dynamic?";
    is(labels(&run, force.clone()), &[(analysis, true)]);
    is(labels(&run, plane), &[(analysis, false)]);
    let mut question = force.clone();
    question["given"] = json!({"analysis": "static"});
    is(labels(&run, question.clone()), &[(analysis, false)]);
    // Only a dynamic run needs masses.
    run.index["mesh"]["materials"] = Value::Null;
    is(labels(&run, question.clone()), &[(analysis, false)]);
    question["given"] = json!({"analysis": "dynamic"});
    // Without accelerations no density helps.
    is(
        labels(&run, question.clone()),
        &[(analysis, false), ("Density", false)],
    );
    run.field("acceleration", "m/s^2", block.at_nodes(|_| [0.; 3]));
    is(
        labels(&run, question.clone()),
        &[(analysis, false), ("Density", true)],
    );
    question["given"]["materials"] = json!([{"density": 1.0}]);
    is(
        labels(&run, question),
        &[(analysis, false), ("Density", false)],
    );

    run.index["analysis"] = "static".into();
    is(labels(&run, energies([])), &[("Law", true)]);
    let mut question = energies([]);
    question["given"] = json!({"materials": [{"law": "elastic"}]});
    let wanted = [
        ("Law", false),
        ("Young's modulus", true),
        ("Poisson's ratio", true),
    ];
    is(labels(&run, question), &wanted);

    run.change("stress", "measure", Value::Null)
        .change("stress", "quantity", Value::Null)
        .change("stress", "unit", Value::Null)
        .change("displacement", "quantity", Value::Null);
    is(
        labels(&run, force.clone()),
        &[("Which field is the stress?", true)],
    );
    let mut question = force;
    question["given"] = json!({"fields": {"stress": {"name": "stress"}}});
    let more = [
        ("Which field is the stress?", false),
        ("Unit of \"stress\" (stress)", false),
        ("Which stress is \"stress\"?", true),
    ];
    is(labels(&run, question.clone()), &more);
    question["given"]["fields"]["stress"]["measure"] = "Cauchy".into();
    let found = labels(&run, question);
    assert!(found.contains(&("Which field is the displacement?".into(), true)));
}

/// A cube of 1 m that TiFEM's elastic law stretches along x, without Poisson's ratio. The stress is given on
/// the deformed body, and the density of the work before the displacement.
fn stretched(stretches: &[f64]) -> Run {
    let block = Block::new(12, [2, 1, 1], [1.; 3]);
    let mut run = Run::new(&block, "static");
    run.index["mesh"]["materials"] = json!([{"law": "elastic", "youngs_modulus": 200,
        "modulus_unit": "GPa", "poissons_ratio": 0.}]);
    for long in stretches {
        let strain = 0.5 * (long * long - 1.);
        let stress = long * 200e9 * strain;
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(8, |_| vec![stress, 0., 0., 0., 0., 0.]),
            )
            .field(
                "displacement",
                "m",
                block.at_nodes(|[x, ..]| [(long - 1.) * x, 0., 0.]),
            )
            .field(
                "work_density",
                "J/m3",
                block.at_points(8, |_| vec![1e11 * strain * strain]),
            );
    }
    run.change("stress", "measure", "Cauchy".into());
    run
}

#[test]
fn an_elastic_body_stores_the_energy_of_its_law_at_any_stretch() {
    let mut run = stretched(&[1.01, 1.1, 1.2]);
    let known = [1.010_025e7, 1.1025e9, 4.84e9];
    let table = run.ask(energies(0..3)).unwrap();
    near(&table.of("elastic_energy"), &known, 1e-9);
    let what = "stored elastic energy and the solver's work density";
    let one = table.compared.iter().find(|one| one.name == what).unwrap();
    assert!(one.is_same && one.part.unwrap() < 1e-9, "{one:?}");
    // The work of the run confirms the law.
    assert!(!table.says("With another law"), "{:?}", table.reasons);
    assert_eq!(table.status("elastic_energy"), Status::Computed);

    // A run of another law has another work.
    let fields = run.index["steps"].as_array().unwrap().len();
    let wrong = run.floats("other", &[2, 8], vec![4e9; 16]);
    run.index["steps"][fields - 1]["fields"]["work_density"]["file"] = wrong["file"].clone();
    let table = run.ask(energies(0..3)).unwrap();
    assert!(
        table.reasons.iter().any(|why| why.starts_with(what)),
        "{:?}",
        table.reasons
    );

    // Without it nothing confirms the law.
    for step in run.index["steps"].as_array_mut().unwrap() {
        step["fields"]
            .as_object_mut()
            .unwrap()
            .remove("work_density");
    }
    let table = run.ask(energies(0..3)).unwrap();
    near(&table.of("elastic_energy"), &known, 1e-9);
    assert!(
        table.says("is up to 22.00 %, in step 2"),
        "{:?}",
        table.reasons
    );
    assert_eq!(table.status("elastic_energy"), Status::Estimate);

    // A material that can flow has no such law, and its strain is that of the Cauchy stress.
    run.index["mesh"]["materials"][0]["law"] = "von_mises".into();
    let table = run.ask(energies(0..1)).unwrap();
    assert!(
        table.says("small elastic strain. This strain is up to 1.02 %, in step 0"),
        "{:?}",
        table.reasons
    );
}

#[test]
fn an_elastic_stretch_leaves_nothing_that_is_not_recoverable() {
    let stretches: Vec<f64> = (1..=50).map(|n| 1. + 0.004 * f64::from(n)).collect();
    let table = stretched(&stretches).ask(energies(0..50)).unwrap();
    near(&table.of("internal_work")[49..], &[4.84e9], 1e-3);
    let rest = table.of("not_recoverable")[49];
    assert!(rest.abs() < 1e-3 * 4.84e9, "{rest}");
}
