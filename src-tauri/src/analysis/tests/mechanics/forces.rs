use super::*;

const STRESS: [f64; 6] = [3., -2., 5., 1.5, -0.7, 0.4];

/// The inside of the unit cube is distorted, and its outside stays.
fn distorted([x, y, z]: Vector) -> Vector {
    let bump = 16. * x * (1. - x) * y * (1. - y) * z * (1. - z);
    let more = [0.2, -0.13, 0.17].map(|a| a * bump);
    [x + more[0], y + more[1], z + more[2]]
}

/// Without curved edges the points integrate exactly where they can.
fn sheared([x, y, z]: Vector) -> Vector {
    [x, y + 0.3 * x, z]
}

fn nodes_force(nodes: &[u32], steps: &[u64]) -> Value {
    json!({"analysis": {"kind": "node_force", "about": [0, 0, 0]}, "set": {"nodes": nodes}, "steps": steps})
}

#[test]
fn a_uniform_stress_balances_in_every_kind_of_element() {
    for (kind, points) in KINDS {
        // Too few points for a curved element, or for one that is distorted.
        let is_exact = !matches!((kind, points), (12, 1) | (24, 4) | (25, 8));
        let block = Block::new(kind, [4; 3], [1.; 3]);
        let block = match is_exact {
            true => block.moved(distorted),
            false => block.moved(sheared),
        };
        let mut run = Run::new(&block, "static");
        let stress = block.at_points(points, |_| STRESS.to_vec());
        run.step().field("stress", "Pa", stress);
        let end = block.nodes_where(|[x, ..]| x == 1.);
        let table = run.ask(nodes_force(&end, &[0])).unwrap();
        let [xx, _, _, xy, xz, _] = STRESS;
        near(&table.vector("force", 0), &[xx, xy, xz], 1e-12);
        assert_eq!(table.column("force_x").unit.as_deref(), Some("N"));
        // Without a load on the sides, which would share the nodes at the edges of the face.
        let stress = block.at_points(points, |_| vec![xx, 0., 0., 0., 0., 0.]);
        run.step().field("stress", "Pa", stress);
        let table = run.ask(nodes_force(&end, &[1])).unwrap();
        if is_exact {
            near(
                &table.vector("moment", 0),
                &[0., 0.5 * xx, -0.5 * xx],
                1e-12,
            );
            assert_eq!(table.status("force_x"), Status::Balanced, "{kind}");
        }
    }
}

/// A beam from x = 0 to `LONG` with the height and the width 1. At its end a force acts along y. The
/// stress is that of Saint-Venant without its part across the width, so it is in equilibrium.
const LONG: f64 = 6.;
const LOAD: f64 = 2.;

fn bending([x, y, _]: Vector) -> Vec<f64> {
    let y = y - 0.5;
    let inertia = 1. / 12.;
    let along = -LOAD * (LONG - x) * y / inertia;
    let shear = LOAD / (2. * inertia) * (0.25 - y * y);
    vec![along, 0., 0., shear, 0., 0.]
}

#[test]
fn a_beam_has_one_shear_force_and_a_moment_that_rises_from_its_end() {
    for (kind, points) in [(12, 8), (25, 8), (25, 27)] {
        // Long enough that the loaded ends are less than a quarter of the nodes.
        let block = Block::new(kind, [12, 2, 1], [LONG, 1., 1.]);
        let mut run = Run::new(&block, "static");
        run.step()
            .field("stress", "Pa", block.at_points(points, bending));
        // Between nodes, and through them.
        for at in [0.5, 2., 3.3, 5.9] {
            let table = run
                .ask(
                    json!({"analysis": {"kind": "plane_force", "point": [at, 0.5, 0.5],
                    "normal": [2, 0, 0]}, "steps": [0]}),
                )
                .unwrap();
            near(&table.vector("force", 0), &[0., LOAD, 0.], 1e-10);
            let moment = LOAD * (LONG - at);
            near(&table.vector("moment", 0), &[0., 0., moment], 1e-10);
            near(&table.of("shear_force"), &[LOAD], 1e-10);
            near(&table.of("bending"), &[moment], 1e-10);
            assert!(table.of("normal_force")[0].abs() < 1e-10);
            assert!(table.of("torsion")[0].abs() < 1e-10);
            assert_eq!(
                table.status("bending"),
                Status::Balanced,
                "{kind} {points} {:?}",
                table.of("force_left_ratio")
            );
        }
        // The support holds the beam against the load.
        let table = run
            .ask(nodes_force(&block.nodes_where(|[x, ..]| x == 0.), &[0]))
            .unwrap();
        near(&table.vector("force", 0), &[0., -LOAD, 0.], 1e-10);
        // A part of the beam, held by the rest of it.
        let part = block.elements_where(|[x, ..]| x > 3.);
        let mut question = nodes_force(&block.nodes_where(|[x, ..]| x == 3.), &[0]);
        question["set"]["elements"] = json!(part);
        question["analysis"]["about"] = json!([3., 0.5, 0.5]);
        let table = run.ask(question).unwrap();
        near(&table.vector("force", 0), &[0., -LOAD, 0.], 1e-10);
        near(&table.vector("moment", 0), &[0., 0., -LOAD * 3.], 1e-10);
    }
}

/// In equilibrium, with a load on the faces at x = 1 and z = 1. The stress of the beam does not tell the
/// orders apart, and its forces are right with both. 8 points in an element with 20 nodes do not integrate
/// this one exactly.
fn cubic([x, _, z]: Vector) -> Vec<f64> {
    vec![6. * x * x * z, 0., 2. * z * z * z, 0., -6. * x * z * z, 0.]
}

#[test]
fn a_wrong_order_of_the_points_gives_no_force_but_the_right_name() {
    for (kind, points, name, other) in [
        (
            12,
            8,
            "hex8-gauss-2x2x2-z-first",
            "hex8-gauss-2x2x2-x-first",
        ),
        (
            25,
            27,
            "hex20-gauss-3x3x3-x-first",
            "hex20-gauss-3x3x3-z-first",
        ),
    ] {
        let block = Block::new(kind, [9, 2, 9], [1.; 3]);
        let mut run = Run::new(&block, "static");
        run.step()
            .field("stress", "Pa", block.at_points(points, cubic));
        run.index["mesh"]["cells"][0]["point_order"] = other.into();
        let mut question = nodes_force(&block.nodes_where(|[x, ..]| x == 1.), &[0]);
        let problem = run.ask(question.clone()).unwrap_err();
        assert!(problem.contains(name), "{problem}");
        question["given"] = json!({"corrected_order": name});
        let table = run.ask(question).unwrap();
        assert_eq!(table.status("force_x"), Status::Balanced);
        // The load of the face, and a part of that of the other one at the edge between them.
        let found = table.vector("force", 0);
        assert!(
            (found[0] - 3.).abs() < 0.5 && (found[2] + 2.).abs() < 0.5,
            "{found:?}"
        );
    }
}

/// Stretched along x, thinner across, then turned about z by `angle`.
fn turned(angle: f64) -> impl Fn(Vector) -> Vector {
    let (sin, cos) = angle.sin_cos();
    move |[x, y, z]: Vector| {
        let (x, y, z) = (1.5 * x, 0.8 * y, 0.9 * z);
        [cos * x - sin * y, sin * x + cos * y, z]
    }
}

/// A Cauchy stress of `size` along the turned x.
fn pulled(angle: f64, size: f64) -> Vec<f64> {
    let (sin, cos) = angle.sin_cos();
    vec![
        size * cos * cos,
        size * sin * sin,
        0.,
        size * sin * cos,
        0.,
        0.,
    ]
}

#[test]
fn a_large_rotation_turns_the_force() {
    let angle = 1.1;
    for (kind, points) in KINDS {
        let block = Block::new(kind, [4, 2, 2], [2., 1., 1.]);
        let displacement = block.at_nodes(|x| {
            let to = turned(angle)(x);
            [to[0] - x[0], to[1] - x[1], to[2] - x[2]]
        });
        let end = block.nodes_where(|[x, ..]| x == 2.);
        let force = [7. * 0.72 * angle.cos(), 7. * 0.72 * angle.sin(), 0.];
        let [x, y, z] = turned(angle)([2., 0.5, 0.5]);
        let moment = [-z * force[1], z * force[0], x * force[1] - y * force[0]];
        let mut run = Run::new(&block, "static");
        run.step()
            .field(
                "stress",
                "MPa",
                block.at_points(points, |_| pulled(angle, 7.)),
            )
            .field(
                "displacement",
                "mm",
                displacement.iter().map(|u| 1e3 * u).collect(),
            )
            .change("stress", "measure", "Cauchy stress".into());
        let table = run.ask(nodes_force(&end, &[0])).unwrap();
        near(&table.vector("force", 0), &force.map(|f| 1e6 * f), 1e-12);
        near(&table.vector("moment", 0), &moment.map(|m| 1e6 * m), 1e-12);
        assert_eq!(table.status("force_x"), Status::Balanced);

        // The same forces from the first Piola-Kirchhoff stress, with nine components.
        let force = force.map(|f| 1e6 * f);
        let row = [force[0], 0., 0., force[1], 0., 0., 0., 0., 0.];
        let stress = block.at_points(points, |_| row.to_vec());
        let mut field = run.floats("piola", &[block.elements.len(), points, 9], stress);
        field["at"] = "point".into();
        field["quantity"] = "stress".into();
        field["unit"] = "Pa".into();
        field["measure"] = "first Piola-Kirchhoff".into();
        field["components"] = json!(["xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz"]);
        run.index["steps"][0]["fields"]["stress"] = field;
        let table = run.ask(nodes_force(&end, &[0])).unwrap();
        near(&table.vector("force", 0), &force, 1e-12);
        near(&table.vector("moment", 0), &moment.map(|m| 1e6 * m), 1e-12);
    }
}

#[test]
fn a_wrong_shape_or_unit_does_not_balance() {
    let block = Block::new(12, [6, 4, 2], [LONG, 1., 1.]);
    // Bent, so that the slopes change from place to place.
    let displacement = block.at_nodes(|[x, y, _]| [-0.2 * x * y, 0.1 * x * x, 0.]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, bending))
        .field("displacement", "m", displacement);
    let question = nodes_force(&block.nodes_where(|[x, ..]| x == 0.), &[0]);
    let status = |run: &Run| run.ask(question.clone()).unwrap().status("force_y");
    assert_eq!(status(&run), Status::Balanced);
    run.change("stress", "measure", "Cauchy".into());
    assert_eq!(status(&run), Status::NotBalanced);
    assert!(run.ask(question.clone()).unwrap().says("Does not balance"));
    // Nor is the work of such forces right.
    let table = run
        .ask(json!({"analysis": {"kind": "energies", "starts_unloaded": true}, "steps": [0]}))
        .unwrap();
    assert_eq!(table.status("internal_work"), Status::NotBalanced);
}

#[test]
fn single_precision_and_supports_that_nobody_named_still_balance() {
    let block = Block::new(12, [12, 3, 3], [LONG, 1., 1.]);
    let mut run = Run::new(&block, "static");
    let stress = block.at_points(8, bending);
    let stress = stress.into_iter().map(|x| f64::from(x as f32)).collect();
    run.step().field("stress", "Pa", stress);
    // Of the two ends only one is chosen.
    let table = run
        .ask(nodes_force(&block.nodes_where(|[x, ..]| x == LONG), &[0]))
        .unwrap();
    near(&table.vector("force", 0), &[0., LOAD, 0.], 1e-6);
    let sent = serde_json::to_value(&table).unwrap();
    assert_eq!(sent["rows"][0]["step"], 0);
    assert_eq!(sent["columns"][1]["name"], "force on the body, y");
    assert_eq!(sent["columns"][1]["status"], "balanced");
    assert!(sent["rows"][0]["values"][1].is_f64());
    assert_eq!(table.status("force_y"), Status::Balanced);
}

#[test]
fn eroded_elements_carry_nothing() {
    // Two bars side by side; one is gone in the second step.
    let block = Block::new(12, [3, 2, 1], [3., 2., 1.]);
    let mut run = Run::new(&block, "static");
    let stress = block.at_points(8, |_| vec![4., 0., 0., 0., 0., 0.]);
    let is_gone: Vec<bool> = (0..6).map(|n| block.middle(n)[1] > 1.).collect();
    run.step().field("stress", "Pa", stress.clone());
    run.erode(vec![false; 6]);
    run.step().field("stress", "Pa", stress).erode(is_gone);
    let end = block.nodes_where(|[x, ..]| x == 3.);
    let table = run.ask(nodes_force(&end, &[1, 0, 1])).unwrap();
    let steps: Vec<_> = table.rows.iter().map(|row| (row.step, row.time)).collect();
    assert_eq!(steps, [(Some(0), Some(0.)), (Some(1), Some(0.5))]);
    near(&table.of("force_x"), &[8., 4.], 1e-12);
    near(&table.of("moment_z"), &[-8., -2.], 1e-12);
    assert!(table.says("up to 3 in a step"));
}

#[test]
fn a_body_that_is_accelerated_needs_a_force() {
    // Pulled at its end, and with the same acceleration everywhere.
    for (kind, points) in KINDS {
        let block = Block::new(kind, [4, 1, 1], [2., 1., 1.]);
        let mut run = Run::new(&block, "dynamic");
        run.index["mesh"]["materials"] = json!([{"density": 3.0, "density_unit": "kg/m^3"}]);
        run.step()
            .field(
                "stress",
                "Pa",
                block.at_points(points, |[x, ..]| vec![15. * x, 0., 0., 0., 0., 0.]),
            )
            .field("acceleration", "m/s^2", block.at_nodes(|_| [5., 0., 0.]));
        let end = block.nodes_where(|[x, ..]| x == 2.);
        let table = run.ask(nodes_force(&end, &[0])).unwrap();
        let force = table.of("force_x")[0];
        assert!((force - 30.).abs() < 2., "{kind}: {force}");
        // With all nodes the forces inside cancel, and the sum is mass times acceleration.
        let all = block.nodes_where(|_| true);
        let table = run.ask(nodes_force(&all, &[0])).unwrap();
        near(&table.vector("force", 0), &[30., 0., 0.], 1e-12);

        // Masses that the run has written go before those from the density.
        let count = block.places.len();
        run.field("nodal_mass", "kg", vec![1.; count]);
        let table = run.ask(nodes_force(&all, &[0])).unwrap();
        near(
            &table.vector("force", 0),
            &[5. * count as f64, 0., 0.],
            1e-12,
        );

        // Without the accelerations there is no reaction, but still a force through a plane.
        run.index["steps"][0]["fields"]
            .as_object_mut()
            .unwrap()
            .remove("acceleration");
        let problem = run.ask(nodes_force(&end, &[0])).unwrap_err();
        assert!(problem.contains("acceleration"), "{problem}");
        let table = run
            .ask(
                json!({"analysis": {"kind": "plane_force", "point": [1, 0, 0], "normal": [1, 0, 0]},
                "steps": [0]}),
            )
            .unwrap();
        assert_eq!(table.status("normal_force"), Status::Unchecked);
        // The stress in the elements beyond the plane goes from 15 to 22.5, and it is tension.
        let force = table.of("normal_force")[0];
        assert!((15. ..22.5).contains(&force), "{force}");
        assert!(table.says("could not be checked"));
    }
}

#[test]
fn a_sum_that_is_always_zero_is_no_answer() {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()));
    let problem = |question: Value| run.ask(question).unwrap_err();
    assert!(problem(nodes_force(&block.nodes_where(|_| true), &[0])).contains("add up to zero"));
    let mut question = nodes_force(&block.nodes_where(|[x, ..]| x == 2.), &[0]);
    question["set"]["elements"] = json!([0]);
    assert!(problem(question).contains("None of the chosen nodes"));
    let plane = json!({"analysis": {"kind": "plane_force", "point": [5, 0, 0], "normal": [1, 0, 0]},
        "steps": [0]});
    assert!(problem(plane).contains("does not cut"));
    let plane = json!({"analysis": {"kind": "plane_force", "point": [1, 0, 0], "normal": [0, 0, 0]},
        "steps": [0]});
    assert!(problem(plane).contains("a direction"));
}

#[test]
fn forces_that_the_run_has_written_go_first() {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()))
        .field(
            "internal_force",
            "kN",
            block.at_nodes(|[x, ..]| [x, 0., 1.]),
        );
    let end = block.nodes_where(|[x, ..]| x == 2.);
    let table = run.ask(nodes_force(&end, &[0])).unwrap();
    near(&table.vector("force", 0), &[8e3, 0., 4e3], 1e-12);
    assert_eq!(table.status("force_x"), Status::Unchecked);
    // They are those of all elements.
    let mut question = nodes_force(&end, &[0]);
    question["set"]["elements"] = json!([1]);
    near(
        &run.ask(question).unwrap().vector("force", 0),
        &[3., 1.5, -0.7],
        1e-12,
    );
}

#[test]
fn what_is_missing_is_said_in_words() {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    let end = block.nodes_where(|[x, ..]| x == 2.);
    let run = || {
        let mut run = Run::new(&block, "static");
        run.step()
            .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()));
        run
    };
    let refused = |change: &dyn Fn(&mut Run), words: &str| {
        let mut run = run();
        change(&mut run);
        let problem = run.ask(nodes_force(&end, &[0])).unwrap_err();
        assert!(problem.contains(words), "{problem}");
        let all = run.possible();
        let found = all.iter().find(|found| found.key == "node_force").unwrap();
        assert!(
            found.missing.iter().any(|reason| reason.contains(words)),
            "{found:?}"
        );
    };
    refused(
        &|run| {
            run.change("stress", "measure", Value::Null);
        },
        "does not say which stress",
    );
    refused(
        &|run| {
            run.change("stress", "measure", "Kirchhoff".into());
        },
        "kirchhoff",
    );
    refused(
        &|run| {
            run.change("stress", "measure", "Cauchy".into());
        },
        "displacement",
    );
    refused(
        &|run| {
            run.change("stress", "quantity", Value::Null);
        },
        "as stress",
    );
    refused(
        &|run| run.index["analysis"] = Value::Null,
        "static or dynamic",
    );
    refused(
        &|run| run.index["mesh"]["cells"][0]["point_order"] = "mine".into(),
        "does not know the places",
    );
    let formulation = |key: &'static str, value: Value| {
        move |run: &mut Run| run.index["mesh"]["cells"][0]["formulation"] = json!({key: value})
    };
    refused(&formulation("f_bar", true.into()), "F-bar");
    refused(
        &formulation("hourglass_control", true.into()),
        "hourglass control",
    );
    let names = json!(["xx", "yy", "zz", "xy", "xz", "zz"]);
    refused(
        &|run| {
            run.change("stress", "components", names.clone());
        },
        "components",
    );

    // The mean of a full element is not its stress.
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(1, |_| STRESS.to_vec()));
    let table = run.ask(nodes_force(&end, &[0])).unwrap();
    assert!(table.says("hourglass"));
    run.index["mesh"]["cells"][0]["formulation"] = json!({"integration": "full"});
    let problem = run.ask(nodes_force(&end, &[0])).unwrap_err();
    assert!(problem.contains("mean"), "{problem}");
}

#[test]
fn the_user_can_say_what_an_old_run_does_not() {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    let end = block.nodes_where(|[x, ..]| x == 2.);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()));
    run.change("stress", "quantity", Value::Null)
        .change("stress", "measure", Value::Null)
        .change("stress", "unit", Value::Null);
    run.index["analysis"] = Value::Null;
    run.index["mesh"]["length_unit"] = Value::Null;
    let mut question = nodes_force(&end, &[0]);
    question["given"] = json!({"analysis": "static", "length_unit": "mm",
        "fields": {"stress": {"name": "stress", "measure": "small strain"}}});
    let table = run.ask(question.clone()).unwrap();
    near(&table.vector("force", 0), &[3., 1.5, -0.7], 1e-12);
    assert_eq!(table.column("force_x").unit, None);
    assert!(table.says("not named, or not known, for: stress"));
    question["given"]["fields"]["stress"]["unit"] = "MPa".into();
    let table = run.ask(question).unwrap();
    near(&table.vector("force", 0), &[3., 1.5, -0.7], 1e-12);
    assert_eq!(table.column("force_x").unit.as_deref(), Some("N"));
}

#[test]
fn a_step_without_a_field_has_no_numbers() {
    let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.step();
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()));
    let end = block.nodes_where(|[x, ..]| x == 2.);
    let table = run.ask(nodes_force(&end, &[0, 1])).unwrap();
    assert_eq!(table.values("force_x")[0], None);
    assert!(table.values("force_x")[1].is_some());
    assert!(table.says("without the field \"stress\": step 0."));
    assert!(run.ask(nodes_force(&end, &[0])).is_err());
    assert!(run.ask(nodes_force(&end, &[7])).is_err());
    assert!(run.ask(nodes_force(&end, &[])).is_err());
}

#[test]
fn a_part_without_stress_does_not_hide_a_wrong_order() {
    let idle = Block::new(12, [20, 10, 5], [1.; 3]).moved(|[x, y, z]| [x + 3., y, z]);
    let block = Block::new(12, [9, 2, 9], [1.; 3]).beside(idle);
    let stress = block.at_points(8, |place| match place[0] > 2. {
        true => vec![0.; 6],
        false => cubic(place),
    });
    let mut run = Run::new(&block, "static");
    run.step().field("stress", "Pa", stress);
    let question = nodes_force(&block.nodes_where(|[x, ..]| x == 1.), &[0]);
    let table = run.ask(question.clone()).unwrap();
    assert_eq!(table.status("force_x"), Status::Balanced);
    run.index["mesh"]["cells"][0]["point_order"] = "hex8-gauss-2x2x2-x-first".into();
    let problem = run.ask(question).unwrap_err();
    assert!(problem.contains("z-first"), "{problem}");
}

#[test]
fn too_few_nodes_with_forces_are_no_check() {
    let block = Block::new(12, [20, 1, 1], [20., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.step().field(
        "stress",
        "Pa",
        block.at_points(8, |[x, ..]| {
            vec![if x < 1. { 1. } else { 0. }, 0., 0., 0., 0., 0.]
        }),
    );
    let table = run
        .ask(nodes_force(&block.nodes_where(|[x, ..]| x == 0.), &[0]))
        .unwrap();
    assert_eq!(table.status("force_x"), Status::Unchecked);
    assert!(table.says("could not be checked"));
}

/// Supports on both faces across z meet the free or loaded sides at the edges.
#[test]
fn one_layer_between_two_supports_balances() {
    for (kind, points) in [(12, 8), (25, 8), (25, 27)] {
        let block = Block::new(kind, [12, 3, 1], [LONG, 1., 1.]);
        let mut run = Run::new(&block, "static");
        let stress = block.at_points(points, |place| {
            let mut stress = bending(place);
            stress[2] = 0.3 * stress[0];
            stress
        });
        run.step().field("stress", "Pa", stress);
        let table = run
            .ask(nodes_force(&block.nodes_where(|[x, ..]| x == 0.), &[0]))
            .unwrap();
        near(&table.vector("force", 0)[..2], &[0., -LOAD], 1e-10);
        let left = table.of("force_left_ratio");
        assert_eq!(
            table.status("force_y"),
            Status::Balanced,
            "{kind} {points} {left:?}"
        );
    }
}

#[test]
fn the_forces_of_a_section_turn_with_it() {
    let angle = 1.1;
    let block = Block::new(12, [4, 2, 2], [2., 1., 1.]);
    let displacement = block.at_nodes(|x| {
        let to = turned(angle)(x);
        [to[0] - x[0], to[1] - x[1], to[2] - x[2]]
    });
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| pulled(angle, 7.)))
        .field("displacement", "m", displacement)
        .change("stress", "measure", "Cauchy".into());
    let mut question = json!({"analysis": {"kind": "plane_force", "point": [0.8, 0.5, 0.5],
        "normal": [2, 0, 0]}, "steps": [0]});
    let table = run.ask(question.clone()).unwrap();
    let size = 7. * 0.72;
    near(&table.of("normal_force"), &[size], 1e-12);
    near(
        &table.vector("force", 0),
        &[size * angle.cos(), size * angle.sin(), 0.],
        1e-12,
    );
    for key in ["shear_force", "torsion", "bending"] {
        assert!(table.of(key)[0].abs() < 1e-10, "{key}: {:?}", table.of(key));
    }
    assert!(table.says("follow the plane as it turns"));
    // A point that the user names stays where it is.
    question["analysis"]["about"] = json!([0, 0, 0]);
    let table = run.ask(question).unwrap();
    let [x, y, _] = turned(angle)([0.8, 0.5, 0.5]);
    let moment = size * (x * angle.sin() - y * angle.cos());
    near(&table.vector("moment", 0)[2..], &[moment], 1e-12);
}

#[test]
fn steps_without_load_do_not_change_the_verdict() {
    let block = Block::new(12, [12, 3, 3], [LONG, 1., 1.]);
    let mut run = Run::new(&block, "static");
    let field = |of: fn(Vector) -> Vec<f64>| block.at_points(8, of);
    run.step().field("stress", "Pa", vec![0.; 6 * 8 * 108]);
    run.step().field("stress", "Pa", field(bending));
    // The rest of an iteration, in no balance.
    run.step().field(
        "stress",
        "Pa",
        field(|[x, y, z]| vec![1e-8 * x * y, 0., 1e-8 * z * x, 0., 1e-8 * y, 0.]),
    );
    run.step().field(
        "stress",
        "Pa",
        field(|[x, y, _]| vec![x * y, 0., 0., 0., 0., 0.]),
    );
    let ask = |steps: &[u64]| {
        run.ask(nodes_force(&block.nodes_where(|[x, ..]| x == 0.), steps))
            .unwrap()
    };
    let status = |table: &Series| table.status("force_y");
    let table = ask(&[0, 1]);
    assert_eq!(status(&table), Status::Balanced);
    let table = ask(&[1, 2]);
    assert_eq!(status(&table), Status::Balanced);
    assert!(table.says("tiny in step 2."));
    assert_eq!(status(&ask(&[2])), Status::NotBalanced);
    assert_eq!(status(&ask(&[0])), Status::Unchecked);
    let table = ask(&[0, 1, 2, 3]);
    assert_eq!(status(&table), Status::NotBalanced);
    assert!(table.says("This is so in step 3."));
}

/// Its weight goes down to z = 0, half of it straight from the lowest elements into the chosen nodes.
#[test]
fn weight_on_the_chosen_nodes_is_named() {
    let block = Block::new(12, [2, 2, 12], [1., 1., 12.]);
    let mut run = Run::new(&block, "static");
    run.step().field(
        "stress",
        "Pa",
        block.at_points(8, |[.., z]| vec![0., 0., z - 12., 0., 0., 0.]),
    );
    let table = run
        .ask(nodes_force(&block.nodes_where(|[.., z]| z == 0.), &[0]))
        .unwrap();
    near(&table.of("force_z"), &[11.5], 1e-12);
    assert!(table.says("Weight, other body forces"));
    assert!(table.says("Possible reasons are gravity"));
}

#[test]
fn a_name_that_studio_does_not_know_is_refused() {
    let (block, mut run) = {
        let block = Block::new(12, [2, 1, 1], [2., 1., 1.]);
        let mut run = Run::new(&block, "static");
        run.step()
            .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()));
        (block, run)
    };
    run.index["mesh"]["cells"][0]["point_order"] = "hex8-gauss-2x2x2-z-first".into();
    let mut question = nodes_force(&block.nodes_where(|[x, ..]| x == 2.), &[0]);
    question["given"] = json!({"point_order": "hex8-gauss-2x2x2-xfirst"});
    let problem = run.ask(question.clone()).unwrap_err();
    assert!(
        problem.contains("xfirst") && problem.contains("2x2x2-x-first"),
        "{problem}"
    );
    question["given"] = json!({"fields": {"displacment": {"name": "u"}}});
    let problem = run.ask(question).unwrap_err();
    assert!(problem.contains("displacment"), "{problem}");
}

/// The bar of `a_body_that_is_accelerated_needs_a_force`, in units that do not fit together.
#[test]
fn units_are_converted_term_by_term_or_the_missing_one_is_named() {
    let block = Block::new(12, [4, 1, 1], [2., 1., 1.]);
    let in_mm = Block::new(12, [4, 1, 1], [2e3, 1e3, 1e3]);
    let mut run = Run::new(&in_mm, "dynamic");
    run.index["mesh"]["length_unit"] = "mm".into();
    run.index["mesh"]["materials"] = json!([{"density": 3.0, "density_unit": "kg/m^3"}]);
    run.step()
        .field(
            "stress",
            "kPa",
            block.at_points(8, |[x, ..]| vec![0.015 * x, 0., 0., 0., 0., 0.]),
        )
        .field("displacement", "mm", block.at_nodes(|_| [0.; 3]))
        .field("acceleration", "mm/s^2", block.at_nodes(|_| [5e3, 0., 0.]))
        .change("stress", "measure", "Cauchy".into());
    let all = nodes_force(&block.nodes_where(|_| true), &[0]);
    let table = run.ask(all.clone()).unwrap();
    near(&table.vector("force", 0), &[30., 0., 0.], 1e-12);
    let plane = json!({"analysis": {"kind": "plane_force", "point": [1e3, 0, 0],
        "normal": [1, 0, 0]}, "steps": [0]});
    let wanted = run.ask(plane.clone()).unwrap().of("normal_force");

    run.change("displacement", "unit", Value::Null);
    let problem = run.ask(all).unwrap_err();
    assert!(problem.contains("displacement"), "{problem}");
    // A force through a plane has no part of the masses.
    run.change("displacement", "unit", "mm".into())
        .change("acceleration", "unit", Value::Null);
    let table = run.ask(plane).unwrap();
    near(&table.of("normal_force"), &wanted, 1e-12);
    assert_eq!(table.column("normal_force").unit.as_deref(), Some("N"));
}

#[test]
fn a_stress_that_is_not_a_number_is_named() {
    let block = Block::new(12, [4, 1, 1], [4., 1., 1.]);
    let mut run = Run::new(&block, "static");
    let mut stress = block.at_points(8, |_| STRESS.to_vec());
    run.step().field("stress", "Pa", stress.clone());
    stress[0] = f64::NAN;
    run.step().field("stress", "Pa", stress);
    let end = block.nodes_where(|[x, ..]| x == 0.);
    let table = run.ask(nodes_force(&end, &[0, 1])).unwrap();
    assert!(table.of("force_x")[1].is_nan());
    assert!(table.says("The stress in step 1 is not a number at 1 integration points"));
    assert!(table.says("There is no force in step 1"));
}

#[test]
fn elements_without_a_usable_shape_are_named() {
    let ask = |change: fn(Vector) -> Vector| {
        let block = Block::new(12, [3, 1, 1], [3., 1., 1.]).moved(change);
        let mut run = Run::new(&block, "static");
        run.step()
            .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()));
        let end = (0..block.places.len() as u32).filter(|node| node % 2 == 0);
        run.ask(nodes_force(&end.collect::<Vec<_>>(), &[0]))
            .unwrap()
    };
    assert!(ask(|[x, y, z]| [x.min(2.), y, z]).says("without volume"));
    assert!(ask(|[x, y, z]| [x, y, -z]).says("inside out"));
}

#[test]
fn sizes_belong_to_the_components() {
    let block = Block::new(12, [4, 2, 2], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()));
    let end = block.nodes_where(|[x, ..]| x == 2.);
    let table = run.ask(nodes_force(&end, &[0])).unwrap();
    let [x, y, z] = table.vector("force", 0);
    near(
        &table.of("force_size"),
        &[(x * x + y * y + z * z).sqrt()],
        1e-12,
    );
    assert_eq!(table.title, "force on 9 selected nodes");
    // All elements in a selection are the whole part.
    let mut question = nodes_force(&end, &[0]);
    question["set"]["elements"] = json!(block.elements_where(|_| true));
    assert_eq!(run.ask(question).unwrap(), table);
}

/// Against a displacement, with the reasons for the worse of the two.
#[test]
fn a_force_keeps_its_status_against_another_curve_and_in_a_file() {
    let block = Block::new(12, [12, 3, 3], [LONG, 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, bending));
    run.step().field(
        "stress",
        "Pa",
        block.at_points(8, |[x, y, _]| vec![x * y, 0., 0., 0., 0., 0.]),
    );
    let end = block.nodes_where(|[x, ..]| x == 0.);
    let way = |steps: &[u64]| {
        let mut way = Series::new("way", vec![Column::new("mean", Some("m".into()))]);
        for step in steps {
            way.rows.push(way.row(*step, None, &[*step as f64]));
        }
        way.finish()
    };
    let good = run.ask(nodes_force(&end, &[0])).unwrap();
    let both = Series::against(&good, 1, &way(&[0]), 0).unwrap();
    assert_eq!(both.status, Status::Balanced);
    let bad = run.ask(nodes_force(&end, &[0, 1])).unwrap();
    let both = Series::against(&bad, 1, &way(&[0, 1]), 0).unwrap();
    assert_eq!(both.status, Status::NotBalanced);
    assert_eq!(both.columns[2].unit.as_deref(), Some("N·m"));
    assert!(both.reasons[0].contains("Does not balance"));

    let text = bad.csv();
    assert!(text.contains("# status: not balanced") && !text.contains("# status of"));
    let again = Series::from_csv("f.csv", &text).unwrap();
    assert_eq!(again.status, Status::NotBalanced);
    // Nobody knows what has happened to a file.
    let again = Series::from_csv("f.csv", &good.csv()).unwrap();
    assert_eq!(again.status, Status::FromFile);
}

/// A run that keeps the undeformed shape, and names its stress as one of the deformed body.
#[test]
fn a_stress_with_the_wrong_name_is_pointed_out() {
    let block = Block::new(12, [12, 4, 2], [LONG, 1., 1.]);
    let displacement = block.at_nodes(|[x, y, _]| [-0.02 * x * y, 0.01 * x * x, 0.]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, bending))
        .field("displacement", "m", displacement)
        .change("stress", "measure", "Cauchy".into());
    let mut question = nodes_force(&block.nodes_where(|[x, ..]| x == 0.), &[0]);
    let energy = json!({"analysis": {"kind": "energies", "starts_unloaded": true}, "steps": [0]});
    for question in [question.clone(), energy] {
        let table = run.ask(question).unwrap();
        assert_eq!(table.status, Status::NotBalanced);
        assert!(table.reasons[1].contains("balance when the stress is taken as small strain"));
    }
    let facts = run.facts(question.clone());
    assert!(facts
        .asks
        .iter()
        .all(|ask| !ask.label.contains("Which stress")));
    assert!(facts.corrections[0]
        .about
        .contains("The run says \"Cauchy\""));
    question["given"] =
        json!({"fields": {"stress": {"name": "stress", "measure": "small strain"}}});
    let table = run.ask(question).unwrap();
    assert_eq!(table.status, Status::Balanced);
    near(&table.vector("force", 0), &[0., -LOAD, 0.], 1e-10);
}

#[test]
fn a_question_is_read_as_the_window_sends_it() {
    let block = Block::new(12, [4, 2, 2], [2., 1., 1.]);
    let mut run = Run::new(&block, "static");
    run.index["analysis"] = Value::Null;
    run.index["mesh"]["materials"] = Value::Null;
    run.step()
        .field("stress", "Pa", block.at_points(8, |_| STRESS.to_vec()))
        .field("acceleration", "m/s^2", block.at_nodes(|_| [0.; 3]));
    let end = json!({"of": "nodes", "changes": [{"add": {"end": {"axis": 0, "is_high": true}}}]});
    let sent = json!({"analysis": {"kind": "node_force", "about": null}, "nodes": end,
        "elements": null, "steps": null, "given": {"analysis": "dynamic", "point_order":
        "hex8-gauss-2x2x2-z-first", "fields": {"stress": {"name": "stress"}}, "materials": [
        {"region": null, "density": 7.8, "density_unit": "kg/m3", "law": "von_mises",
        "has_kinematic_hardening": false}]}});
    let opened = run.open();
    let question: Question = serde_json::from_value(sent).unwrap();
    let table = ask(&opened, &question).unwrap();
    near(&table.vector("force", 0), &[3., 1.5, -0.7], 1e-12);
    let told = serde_json::to_value(facts(&opened, &question).unwrap()).unwrap();
    assert_eq!(told["analyses"][0]["missing"], json!([]));
    assert_eq!(told["asks"][1]["what"], json!({"kind": "analysis"}));
    let density = json!({"kind": "material", "region": null, "key": "density"});
    assert_eq!(told["asks"][2]["what"], density);
    assert_eq!(told["asks"][2]["units"][0], "kg/m3");
    assert_eq!(
        told["corrections"][0]["what"],
        json!({"kind": "measure", "name": "stress"})
    );
}
