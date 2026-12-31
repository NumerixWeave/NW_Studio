//! What the forces say about the order of the integration points, and what they do not.

use super::*;
use crate::analysis::asks::What;

const Z_FIRST: &str = "hex8-gauss-2x2x2-z-first";
const X_FIRST: &str = "hex8-gauss-2x2x2-x-first";

fn at_end(block: &Block, end: f64) -> Value {
    let nodes = block.nodes_where(|[x, ..]| x == end);
    json!({"analysis": {"kind": "node_force"}, "set": {"nodes": nodes}})
}

fn work() -> Value {
    json!({"analysis": {"kind": "energies", "starts_unloaded": true}})
}

/// In equilibrium, with loads on two faces and shear. Only one order balances.
fn cubic([x, _, z]: Vector) -> Vec<f64> {
    vec![6. * x * x * z, 0., 2. * z * z * z, 0., -6. * x * z * z, 0.]
}

fn why(table: &Series, words: &str) -> bool {
    table.reasons.iter().any(|reason| reason.contains(words))
}

/// The stress does not change along the beam, so the forces of both orders cancel at its nodes. The
/// moments at the ends are not the same.
#[test]
fn an_order_that_bending_cannot_confirm_is_named() {
    let block = Block::new(12, [8, 4, 4], [4., 1., 1.]);
    let mut run = Run::new(&block, "static");
    let stress = block.at_points(8, |[.., z]| vec![200. * (z - 0.5), 0., 0., 0., 0., 0.]);
    run.step().field("stress", "Pa", stress).field(
        "displacement",
        "m",
        block.at_nodes(|[x, _, z]| [x * (z - 0.5), 0., 0.]),
    );
    let force = at_end(&block, 4.);
    // The order of the stress is the one that Studio takes, but nobody has said so.
    let table = run.ask(force.clone()).unwrap();
    near(&table.of("moment_y"), &[200. / 12.], 1e-12);
    assert_eq!(table.status("moment_y"), Status::Estimate);
    assert!(why(&table, "does not name the order") && why(&table, "Name the order"));
    assert!(why(&table, "then differ by 6."), "{:?}", table.reasons);
    let table = run.ask(work()).unwrap();
    assert!(why(&table, "does not name the order"));
    // A name makes it the word of the run, right or wrong. The check still cannot confirm it.
    for (name, moment) in [(Z_FIRST, 200. / 12.), (X_FIRST, 15.625)] {
        run.index["mesh"]["cells"][0]["point_order"] = name.into();
        let table = run.ask(force.clone()).unwrap();
        near(&table.of("moment_y"), &[moment], 1e-12);
        assert_eq!(table.status("moment_y"), Status::Balanced);
        assert!(why(&table, "cannot confirm the order"));
        assert!(why(&run.ask(work()).unwrap(), "cannot confirm the order"));
    }
}

#[test]
fn an_order_that_the_forces_confirm_needs_no_name() {
    let block = Block::new(12, [9, 2, 9], [1.; 3]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(8, cubic))
        .field("displacement", "m", block.at_nodes(|x| x));
    let table = run.ask(at_end(&block, 1.)).unwrap();
    assert_eq!(table.status("force_x"), Status::Balanced);
    assert!(table.says("With \"hex8-gauss-2x2x2-x-first\" the nodes do not balance"));
    assert!(!why(&table, "order"));

    // With the wrong name there is no force, the work says why, and the user can correct the name.
    run.index["mesh"]["cells"][0]["point_order"] = X_FIRST.into();
    assert!(run.ask(at_end(&block, 1.)).is_err());
    let table = run.ask(work()).unwrap();
    assert_eq!(table.status("internal_work"), Status::NotBalanced);
    assert!(why(&table, Z_FIRST), "{:?}", table.reasons);
    for mut question in [at_end(&block, 1.), work()] {
        let facts = run.facts(question.clone());
        assert!(facts.asks.iter().all(|ask| ask.what != What::PointOrder));
        let mut corrections = facts.corrections.iter();
        let ask = corrections
            .find(|ask| ask.what == What::CorrectedOrder)
            .unwrap();
        assert!(ask.about.contains(X_FIRST) && ask.choices.len() == 2);
        question["given"] = json!({"corrected_order": Z_FIRST});
        let table = run.ask(question).unwrap();
        assert!(table.says("Checked") && why(&table, "in the order \"hex8-gauss-2x2x2-z-first\""));
    }
}

/// Points of a table with the upper triangle first, or of hexahedra in another order. The nodes balance
/// with the known orders too, and the moments are wrong.
#[test]
fn points_of_an_own_table_give_no_force_whatever_order_is_named() {
    let of_wedges = ["012", "021"].map(|corners| format!("wedge6-gauss-3x2-corners-{corners}"));
    let of_hexahedra = [Z_FIRST, X_FIRST].map(String::from);
    for (kind, points, orders, own) in [
        (13, 6, &of_wedges, "own-table"),
        (13, 6, &of_wedges, "own-6-nodes-6-points"),
        (12, 8, &of_hexahedra, "own-table"),
        (12, 8, &of_hexahedra, "own-8-nodes-8-points"),
    ] {
        let block = Block::new(kind, [4, 1, 1], [4., 1., 1.]);
        let mut run = Run::new(&block, "static");
        let bending = |[.., z]: Vector| vec![200. * (z - 0.5), 0., 0., 0., 0., 0.];
        let mut stress = block.at_points(points, bending);
        for element in stress.chunks_exact_mut(points * 6) {
            element.rotate_left(points / 2 * 6);
        }
        let moved = block.at_nodes(|[x, _, z]| [x * (z - 0.5), 0., 0.]);
        run.step()
            .field("stress", "Pa", stress)
            .field("displacement", "m", moved);
        run.index["mesh"]["cells"][0]["point_order"] = own.into();
        for (question, is_force) in [(at_end(&block, 4.), true), (work(), false)] {
            let facts = run.facts(question.clone());
            let mut asks = facts.asks.iter().chain(&facts.corrections);
            assert!(asks.all(|ask| !matches!(ask.what, What::PointOrder | What::CorrectedOrder)));
            for key in ["point_order", "corrected_order"] {
                for order in orders {
                    let mut question = question.clone();
                    question["given"] = json!({ key: order });
                    let found = run.ask(question);
                    let is_said = match &found {
                        Err(problem) => problem.contains("points of their own"),
                        Ok(table) => !is_force && table.says("points of their own"),
                    };
                    assert!(is_said, "{kind} {key} {order}: {:?}", found.err());
                }
            }
        }
    }
}

/// TiFEM has no points of its own for a wedge, so Studio must not assume any.
#[test]
fn wedges_without_a_named_order_give_forces_only_when_the_user_names_it() {
    let block = Block::new(13, [9, 2, 9], [1.; 3]);
    let mut run = Run::new(&block, "static");
    run.step()
        .field("stress", "Pa", block.at_points(6, cubic))
        .field("displacement", "m", block.at_nodes(|x| x));
    let wanted = run.ask(at_end(&block, 1.)).unwrap();
    assert_eq!(wanted.status("force_x"), Status::Balanced);
    run.index["mesh"]["cells"][0]["point_order"] = Value::Null;
    let mut question = at_end(&block, 1.);
    let problem = run.ask(question.clone()).unwrap_err();
    assert!(problem.contains("does not name the order"), "{problem}");
    let facts = run.facts(question.clone());
    let ask = facts.asks.iter().find(|ask| ask.what == What::PointOrder);
    let ask = ask.unwrap();
    assert!(ask.is_needed && ask.choices.len() == 2);
    assert!(ask.about.contains("no usual one"), "{}", ask.about);
    question["given"] = json!({"point_order": OF_WEDGES});
    let table = run.ask(question).unwrap();
    near(&table.vector("force", 0), &wanted.vector("force", 0), 1e-12);
    // The nodes may balance with the other order too, so the numbers rest on the answer.
    assert!(why(&table, "is your answer") && !why(&wanted, "is your answer"));
}

/// The triangles counted the other way round, as in VTK before 9.7. All determinants are negative.
#[test]
fn wedges_with_the_older_order_of_nodes_have_the_same_forces() {
    let mut block = Block::new(13, [9, 2, 9], [1.; 3]);
    let stress = block.at_points(6, cubic);
    let forces = |block: &Block, order: &str| {
        let mut run = Run::new(block, "static");
        run.step().field("stress", "Pa", stress.clone()).field(
            "displacement",
            "m",
            block.at_nodes(|x| x),
        );
        run.index["mesh"]["cells"][0]["point_order"] = order.into();
        run.ask(at_end(block, 1.))
    };
    let one = forces(&block, OF_WEDGES).unwrap();
    for nodes in &mut block.elements {
        *nodes = [0, 2, 1, 3, 5, 4].map(|node| nodes[node]).to_vec();
    }
    let other = forces(&block, "wedge6-gauss-3x2-corners-021").unwrap();
    for key in ["force", "moment"] {
        near(&other.vector(key, 0), &one.vector(key, 0), 1e-12);
    }
    assert_eq!(other.status("force_x"), Status::Balanced);
    assert!(!other.says("inside out") && !why(&other, "inside out"));
}

/// One layer of nodes goes through the layer below, which turns whole elements inside out.
#[test]
fn elements_that_the_displacement_turns_inside_out_are_named_in_both_orders_of_nodes() {
    for (kind, points, is_older) in [(12, 8, false), (13, 6, false), (13, 6, true)] {
        let mut block = Block::new(kind, [3; 3], [1.; 3]);
        if is_older {
            for nodes in &mut block.elements {
                *nodes = [0, 2, 1, 3, 5, 4].map(|node| nodes[node]).to_vec();
            }
        }
        for down in [0., 0.5] {
            let mut run = Run::new(&block, "static");
            let is_moved = |z: f64| (z - 2. / 3.).abs() < 1e-9;
            let moved = block.at_nodes(|[.., z]| [0., 0., if is_moved(z) { -down } else { 0. }]);
            run.step()
                .field("stress", "Pa", block.at_points(points, |_| vec![1.; 6]))
                .field("displacement", "m", moved)
                .change("stress", "measure", "Cauchy stress".into());
            let nodes = json!({"nodes": block.nodes_where(|_| true)});
            let question = json!({"analysis": {"kind": "energies", "starts_unloaded": true},
                "set": nodes});
            let table = run.ask(question).unwrap();
            assert_eq!(
                table.says("turned inside out"),
                down > 0.,
                "{kind} {is_older}"
            );
        }
    }
}

/// Two entries of elements, and only the first names its order.
#[test]
fn an_answer_does_not_replace_the_order_of_other_elements() {
    let block = Block::new(12, [9, 2, 9], [1.; 3]);
    let mut run = Run::new(&block, "static");
    let mut stress = block.at_points(8, cubic);
    run.step().field("stress", "Pa", stress.clone());
    let question = at_end(&block, 1.);
    let wanted = run.ask(question.clone()).unwrap();

    let (count, first) = (block.elements.len(), 60);
    for element in stress.chunks_exact_mut(8 * 6).take(first) {
        let old = element.to_vec();
        for (point, row) in element.chunks_exact_mut(6).enumerate() {
            let from = (point & 1) << 2 | (point & 2) | point >> 2;
            row.copy_from_slice(&old[from * 6..][..6]);
        }
    }
    run.index["steps"][0]["fields"]["stress"]["file"] =
        run.floats("both", &[count, 8, 6], stress)["file"].clone();
    let entry = |name: &str, elements: &[Vec<u32>]| {
        let nodes = elements.iter().flatten().map(|node| *node as i32);
        let mut cells = run.whole(name, &[elements.len(), 8], nodes);
        cells["vtk_type"] = 12.into();
        cells
    };
    let (mut named, other) = (
        entry("a", &block.elements[..first]),
        entry("b", &block.elements[first..]),
    );
    named["point_order"] = X_FIRST.into();
    run.index["mesh"]["cells"] = json!([named, other]);
    for given in [json!({}), json!({"point_order": Z_FIRST})] {
        let mut question = question.clone();
        question["given"] = given;
        let table = run.ask(question).unwrap();
        near(&table.vector("force", 0), &wanted.vector("force", 0), 1e-12);
        assert_eq!(table.status("force_x"), Status::Balanced);
    }
    let mut wrong = question;
    wrong["given"] = json!({"point_order": X_FIRST});
    assert!(run.ask(wrong).unwrap_err().contains(Z_FIRST));
}
