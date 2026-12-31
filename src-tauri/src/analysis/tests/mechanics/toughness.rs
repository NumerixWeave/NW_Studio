//! JIc from series, and from a run on disk through J.

use super::*;
use crate::analysis::fracture::tests::plate;
use crate::analysis::series::Row;
use crate::analysis::toughness::answer as toughness;

/// A table with a row for each step, without what a run would say about it.
fn table(columns: &[(&str, &str)], rows: Vec<Vec<Option<f64>>>) -> Series {
    let columns = columns
        .iter()
        .map(|(name, unit)| Column::new(*name, (!unit.is_empty()).then(|| unit.to_string())));
    let mut series = Series::new("made up", columns.collect());
    series.rows = (0..)
        .zip(rows)
        .map(|(step, values)| Row {
            step: Some(step),
            time: Some(step as f64),
            values,
        })
        .collect();
    series.finish()
}

/// `J = 200 sqrt(extension)`, whose crossing with the line at 0.2 mm is the root of a quadratic equation.
fn curve() -> Vec<Vec<Option<f64>>> {
    let extensions = (1..=60).map(|i| 0.03 * f64::from(i));
    extensions
        .map(|x| vec![Some(x), Some(200. * x.sqrt())])
        .collect()
}

fn truth() -> f64 {
    let line = 1000.;
    200. * (200. + (200_f64 * 200. + 4. * line * line * 0.2).sqrt()) / (2. * line)
}

fn question(tables: Vec<Series>, curve: Value) -> Value {
    json!({"tables": tables, "curve": curve, "extension": "with_blunting", "fronts": "uniform",
        "specimen": {"kind": "compact", "width": 50.0, "crack": 27.5, "thickness": 25.0,
            "net_thickness": 20.0, "unit": "mm"},
        "metal": {"yield_strength": 450.0, "ultimate_strength": 550.0, "unit": "MPa", "young": 200.0,
            "young_unit": "GPa", "poisson": 0.3}})
}

fn growth(j: [usize; 2], extension: [usize; 2]) -> Value {
    json!({"from": "growth", "j": {"table": j[0], "column": j[1]},
        "extension": {"table": extension[0], "column": extension[1]}})
}

fn ask(question: &Value) -> Result<Vec<Series>, String> {
    toughness(&serde_json::from_value(question.clone()).unwrap())
}

fn single(series: &Series, name: &str) -> Option<f64> {
    series
        .singles
        .iter()
        .find(|one| one.name == name)
        .unwrap()
        .value
}

#[test]
fn a_curve_has_its_toughness_whatever_its_units_are() {
    let plain = table(&[("a", "mm"), ("J", "kJ/m²")], curve());
    let asked = question(vec![plain], growth([0, 1], [0, 0]));
    let [found] = &ask(&asked).unwrap()[..] else {
        panic!("one table")
    };
    near(&[single(found, "JIc").unwrap()], &[truth()], 1e-6);
    assert_eq!(single(found, "JQ"), single(found, "JIc"));
    let k = (200e3 / 0.91 * truth() / 1000.).sqrt();
    near(&[single(found, "KJIc").unwrap()], &[k], 1e-6);
    assert!(found.checks.iter().all(|check| check.holds) && found.checks.len() > 10);
    assert_eq!(found.status, Status::Estimate);
    let reasons = found.reasons.join(" ");
    for words in [
        "front is uniform",
        "taken to contain the blunting",
        "estimate from a simulation",
        "a0 27.5",
    ] {
        assert!(reasons.contains(words), "{words}: {reasons}");
    }
    let csv = found.csv();
    assert!(
        csv.contains("# JIc: ")
            && csv.contains(" kJ/m²\n")
            && csv.contains("# holds, rule of the size")
    );

    // Metres and J/m², and another table for each column, with a step that has no extension.
    let mut all = curve();
    all.insert(0, vec![None, Some(1.)]);
    let scaled = |column: usize, by: f64| -> Vec<Vec<Option<f64>>> {
        all.iter()
            .map(|row| vec![row[column].map(|x| by * x)])
            .collect()
    };
    let tables = vec![
        table(&[("J", "J/m^2")], scaled(1, 1e3)),
        table(&[("a", "")], scaled(0, 1e-3)),
    ];
    let mut asked = question(tables, growth([0, 0], [1, 0]));
    assert!(ask(&asked)
        .unwrap_err()
        .contains("Nobody has named the unit of \"a\""));
    asked["curve"]["extension"]["unit"] = "m".into();
    asked["specimen"] = json!({"kind": "compact", "width": 0.05, "crack": 0.0275, "thickness": 0.025,
        "net_thickness": 0.02, "unit": "m"});
    let other = &ask(&asked).unwrap()[0];
    near(&[single(other, "JIc").unwrap()], &[truth()], 1e-6);
    assert!(other
        .reasons
        .iter()
        .any(|text| text.starts_with("1 of 61 steps have only one")));
    asked["curve"]["extension"]["unit"] = "inch".into();
    assert!(ask(&asked)
        .unwrap_err()
        .contains("does not know the unit \"inch\""));
}

#[test]
fn the_chart_has_the_points_and_all_lines() {
    let asked = question(
        vec![table(&[("a", "mm"), ("J", "N/mm")], curve())],
        growth([0, 1], [0, 0]),
    );
    let found = &ask(&asked).unwrap()[0];
    assert_eq!((found.across, found.columns.len()), (Some(0), 7));
    let of = |column: usize| -> Vec<[f64; 2]> {
        let rows = found.rows.iter();
        rows.filter_map(|row| Some([row.values[0]?, row.values[column]?]))
            .collect()
    };
    let (used, left_out) = (of(1), of(2));
    assert_eq!(used.len() + left_out.len(), 60);
    let offset = |[x, j]: &[f64; 2]| x - j / 1000.;
    assert!(used.iter().all(|at| (0.15..1.5).contains(&offset(at))));
    assert!(left_out.iter().all(|at| !(0.15..1.5).contains(&offset(at))));
    assert!(found.columns[1].is_dots && found.columns[2].is_dots && !found.columns[3].is_dots);
    for [x, j] in of(3) {
        near(&[j], &[200. * x.sqrt()], 1e-9);
    }
    let offsets = |column: usize| of(column).iter().map(offset).collect::<Vec<_>>();
    near(&offsets(4), &[0.; 2], 1e-9);
    near(&offsets(5), &[0.15, 0.15, 1.5, 1.5], 1e-9);
    near(&offsets(6), &[0.2, 0.2], 1e-9);
    // The two exclusion lines are not joined.
    let rows = found.rows.iter().filter(|row| row.values[0].is_some());
    let gap = rows
        .map(|row| row.values[5])
        .skip_while(Option::is_none)
        .collect::<Vec<_>>();
    assert!(gap[1].is_some() && gap[2].is_none() && gap[3].is_some());
}

#[test]
fn a_rule_that_fails_takes_the_toughness_away() {
    let of = |change: &dyn Fn(&mut Value)| {
        let mut asked = question(
            vec![table(&[("a", "mm"), ("J", "kJ/m2")], curve())],
            growth([0, 1], [0, 0]),
        );
        change(&mut asked);
        ask(&asked).unwrap().remove(0)
    };
    let thin = of(&|asked| {
        asked["specimen"]["thickness"] = 2.0.into();
        asked["specimen"]["net_thickness"] = 2.0.into();
    });
    assert!(single(&thin, "JQ").is_some() && single(&thin, "JIc").is_none());
    assert!(single(&thin, "KJIc").is_none());
    assert!(
        thin.reasons[0].starts_with("JQ is not JIc"),
        "{:?}",
        thin.reasons
    );
    let failed: Vec<_> = thin.checks.iter().filter(|check| !check.holds).collect();
    assert!(failed.len() == 1 && failed[0].rule.starts_with("rule of the size"));
    let short = of(&|asked| asked["specimen"]["crack"] = 15.0.into());
    assert!(single(&short, "JQ").is_none() && short.csv().contains("# JQ: none"));
    // Fronts at nine places, of which one stays behind.
    let bent = of(&|asked| {
        let mut last = [29.3; 9];
        last[0] = 28.;
        asked["fronts"] = json!({"at": {"first": vec![27.5; 9], "last": last}});
    });
    assert!(bent
        .checks
        .iter()
        .any(|check| !check.holds && check.text.starts_with("Growth at each place")));
    let torn = of(&|asked| {
        asked["extension"] = "only_tearing".into();
        // Nothing is torn at the start.
        let rows = asked["tables"][0]["rows"].as_array_mut().unwrap();
        rows.insert(0, json!({"step": null, "time": null, "values": [0.0, 0.0]}));
    });
    assert!(single(&torn, "JIc").unwrap() < 0.9 * truth());
}

#[test]
fn an_extension_that_does_not_suit_is_refused_or_named() {
    let ask_with = |name: &str| {
        let made = table(&[(name, "mm"), ("J", "kJ/m2")], curve());
        let mut asked = question(vec![made], growth([0, 1], [0, 0]));
        let with_blunting = ask(&asked);
        asked["extension"] = "only_tearing".into();
        (with_blunting, ask(&asked))
    };
    let refused = |name: &str, why: &str| {
        let both = ask_with(name);
        for found in [both.0, both.1] {
            assert!(found.unwrap_err().contains(why), "{name}");
        }
    };
    refused("extension to any side", "not for a resistance curve");
    for name in [
        "length",
        "length with branches",
        "mean length over a front of 5.0",
        "tip x",
        "thickness of crack 1",
        "longest crack",
    ] {
        refused(name, "and not what it has grown");
    }
    let (with_blunting, along) = ask_with("extension along +x");
    assert!(with_blunting.unwrap_err().contains("only tearing"));
    let along = along.unwrap();
    assert!(along[0]
        .reasons
        .iter()
        .any(|text| text.contains("farthest place of the front")));
    let (with_blunting, mean) = ask_with("mean extension over a front of 5.0");
    assert!(with_blunting.unwrap_err().contains("only tearing"));
    let mean = mean.unwrap();
    assert!(mean[0]
        .reasons
        .iter()
        .any(|text| text.contains("before that step is missing")));
    // A file has no steps to compare with those of the run.
    let run = table(
        &[("J", "kJ/m2")],
        curve().into_iter().map(|row| vec![row[1]]).collect(),
    );
    let mut file = table(
        &[("a", "mm")],
        curve().into_iter().map(|row| vec![row[0]]).collect(),
    );
    file.rows.iter_mut().for_each(|row| row.step = None);
    let problem = ask(&question(vec![run, file], growth([0, 0], [1, 0]))).unwrap_err();
    assert!(problem.contains("from the same file"));
}

/// A test whose plastic displacement grows while its crack does.
fn record(is_extension: bool) -> Series {
    let rows = (0..=40).map(|i| {
        let t = f64::from(i) / 40.;
        let grown = 2. * (t - 0.5).max(0.);
        let size = match is_extension {
            true => (i > 20).then_some(grown),
            false => Some(27.5 + grown),
        };
        vec![Some(30. * (1. - (-6. * t).exp())), Some(2. * t), size]
    });
    table(
        &[("force", "kN"), ("way", "mm"), ("crack", "mm")],
        rows.collect(),
    )
}

fn test_of(crack_as: &str) -> Value {
    json!({"from": "test", "force": {"table": 0, "column": 0}, "displacement": {"table": 0, "column": 1},
        "crack": {"table": 0, "column": 2}, "crack_as": crack_as, "force_times": 1.0,
        "displacement_times": 1.0, "stiffness": "young"})
}

#[test]
fn force_and_displacement_give_j_and_then_the_toughness() {
    use crate::analysis::fracture::resistance::*;
    let source = record(false);
    let found = ask(&question(vec![source.clone()], test_of("size"))).unwrap();
    assert_eq!(found.len(), 2);
    let records: Vec<Record> = source
        .rows
        .iter()
        .map(|row| Record {
            force: 1e3 * row.values[0].unwrap(),
            displacement: row.values[1].unwrap(),
            crack: row.values[2].unwrap(),
        })
        .collect();
    let specimen = Specimen {
        kind: Kind::Compact,
        width: 50.,
        crack: 27.5,
        thickness: 25.,
        net_thickness: 20.,
    };
    let metal = Metal {
        yield_strength: 450.,
        ultimate_strength: 550.,
        young: 200e3,
        poisson: 0.3,
    };
    let known = j_of_test(&specimen, &metal, Stiffness::Young, &records).unwrap();
    let j: Vec<f64> = found[0]
        .rows
        .iter()
        .map(|row| row.values[0].unwrap())
        .collect();
    near(&j, &known.j, 1e-12);
    assert_eq!(found[0].rows[3].step, Some(3));
    assert!(found[1].title.starts_with("JIc from the force"));
    // An extension that begins late stands for the same crack, and the table says so.
    let late = ask(&question(vec![record(true)], test_of("extension"))).unwrap();
    let same: Vec<f64> = late[0]
        .rows
        .iter()
        .map(|row| row.values[0].unwrap())
        .collect();
    near(&same, &known.j, 1e-12);
    assert!(late[0]
        .reasons
        .iter()
        .any(|text| text.contains("taken as a0")));
    // Half of the force of half the thickness.
    let mut half = source.clone();
    half.rows
        .iter_mut()
        .for_each(|row| row.values[0] = row.values[0].map(|x| 0.5 * x));
    let mut asked = question(vec![half], test_of("size"));
    asked["curve"]["force_times"] = 2.0.into();
    let twice: Vec<f64> = ask(&asked).unwrap()[0]
        .rows
        .iter()
        .map(|row| row.values[0].unwrap())
        .collect();
    near(&twice, &known.j, 1e-12);
    let mut other = source;
    other
        .rows
        .iter_mut()
        .for_each(|row| row.values[0] = row.values[0].map(|x| -x));
    let problem = ask(&question(vec![other], test_of("size"))).unwrap_err();
    assert!(problem.contains("opposite signs"));
}

/// All choices of the window reach the formulas.
#[test]
fn a_test_has_the_formulas_of_its_specimen() {
    use crate::analysis::fracture::resistance::*;
    let source = record(false);
    let mut seen = Vec::new();
    for (kind, kind_name) in [
        (Kind::Bend, "bend"),
        (Kind::Compact, "compact"),
        (Kind::Disk, "disk"),
    ] {
        for (stiffness, name) in [
            (Stiffness::Young, "young"),
            (Stiffness::PlaneStrain, "plane_strain"),
        ] {
            let records: Vec<Record> = (source.rows.iter())
                .map(|row| Record {
                    force: 1e3 * row.values[0].unwrap(),
                    displacement: 2. * row.values[1].unwrap(),
                    crack: row.values[2].unwrap(),
                })
                .collect();
            let specimen = Specimen {
                kind,
                width: 50.,
                crack: 27.5,
                thickness: 25.,
                net_thickness: 20.,
            };
            let metal = Metal {
                yield_strength: 450.,
                ultimate_strength: 550.,
                young: 200e3,
                poisson: 0.3,
            };
            let known = j_of_test(&specimen, &metal, stiffness, &records).unwrap();
            let mut asked = question(vec![source.clone()], test_of("size"));
            asked["specimen"]["kind"] = kind_name.into();
            asked["curve"]["stiffness"] = name.into();
            asked["curve"]["displacement_times"] = 2.0.into();
            let found = ask(&asked).unwrap();
            let j: Vec<f64> = (found[0].rows.iter())
                .map(|row| row.values[0].unwrap())
                .collect();
            near(&j, &known.j, 1e-12);
            seen.push(known.j[40]);
        }
    }
    // They differ, so none can stand for another.
    for (at, one) in seen.iter().enumerate() {
        assert!(
            seen[..at]
                .iter()
                .all(|other| (one / other - 1.).abs() > 1e-4),
            "{seen:?}"
        );
    }
}

/// A steel specimen in `record` that starts elastic: its force rises to a limit.
fn fitting_record(force_times: f64) -> Series {
    let mut made = record(false);
    for row in &mut made.rows {
        let force = row.values[0].unwrap();
        // The elastic part of the displacement, for 1e-5 mm for each newton, and the plastic one.
        let plastic = (row.values[1].unwrap() - 0.35).max(0.);
        row.values[1] = Some(1e-2 * force + plastic);
        row.values[0] = Some(force_times * force);
    }
    made
}

#[test]
fn a_wrong_force_or_first_crack_gives_no_toughness() {
    let right = &ask(&question(vec![fitting_record(1.)], test_of("size"))).unwrap()[1];
    let failed = |found: &Series| -> Vec<String> {
        let all = found.checks.iter().filter(|check| !check.holds);
        all.map(|check| check.text.clone()).collect()
    };
    assert!(single(right, "JIc").is_some(), "{:?}", failed(right));
    let half = &ask(&question(vec![fitting_record(0.5)], test_of("size"))).unwrap()[1];
    assert!(single(half, "JQ").is_none() && single(half, "JIc").is_none());
    assert!(
        failed(half)
            .iter()
            .any(|text| text.contains("Look first at the force")),
        "{:?}",
        failed(half)
    );
    let mut asked = question(vec![fitting_record(0.5)], test_of("size"));
    asked["curve"]["force_times"] = 2.0.into();
    let twice = &ask(&asked).unwrap()[1];
    near(
        &[single(twice, "JIc").unwrap()],
        &[single(right, "JIc").unwrap()],
        1e-9,
    );
    // The crack was typed 0.2 mm longer than it is in the first step.
    let mut asked = question(vec![fitting_record(1.)], test_of("size"));
    asked["specimen"]["crack"] = 27.7.into();
    let other = &ask(&asked).unwrap()[1];
    assert!(single(other, "JIc").is_none());
    assert!(
        failed(other)[0].contains("-0.200 mm. The crack at the start"),
        "{:?}",
        failed(other)
    );
}

#[test]
fn sizes_from_the_compliance_need_the_place_of_the_maximum_force() {
    let mut asked = question(
        vec![table(&[("a", "mm"), ("J", "kJ/m2")], curve())],
        growth([0, 1], [0, 0]),
    );
    asked["extension"] = "from_compliance".into();
    assert!(ask(&asked)
        .unwrap_err()
        .contains("before the maximum force"));
    asked["before_maximum"] = 20.into();
    let found = &ask(&asked).unwrap()[0];
    let has = |text: &str| found.checks.iter().any(|check| check.text.contains(text));
    assert!(has("for the original crack size: 20."));
    // In a test the force tells it: here it rises to the last of 41 steps.
    let mut asked = question(vec![record(false)], test_of("size"));
    asked["extension"] = "from_compliance".into();
    let found = &ask(&asked).unwrap()[1];
    let has = |text: &str| found.checks.iter().any(|check| check.text.contains(text));
    assert!(has("for the original crack size: 40."));
}

/// From the files of a run to JIc: each step has the load that gives J of the curve at its extension.
#[test]
fn a_run_goes_all_the_way_to_the_toughness() {
    let model = plate();
    let mut run = Run::new(
        &Block {
            kind: 12,
            places: model.body.places.clone(),
            elements: model.body.groups[0]
                .nodes
                .chunks(8)
                .map(<[u32]>::to_vec)
                .collect(),
        },
        "static",
    );
    run.index["mesh"]["materials"] = json!([{"law": "elastic", "youngs_modulus": 200.0,
        "modulus_unit": "Pa", "poissons_ratio": 0.3}]);
    let known = crate::analysis::fracture::fracture(
        &model.body,
        &model.step(),
        &model.crack,
        Some(&crate::analysis::fracture::tests::STEEL),
        6,
    )
    .unwrap();
    let wanted: Vec<Vec<Option<f64>>> = curve().into_iter().step_by(3).collect();
    for row in &wanted {
        // From kJ/m² to J/m².
        let load = (1e3 * row[1].unwrap() / known.value.j).sqrt();
        run.step()
            .field(
                "stress",
                "Pa",
                model.stress.iter().flatten().map(|x| load * x).collect(),
            )
            .field(
                "displacement",
                "m",
                model
                    .displacement
                    .iter()
                    .flatten()
                    .map(|x| load * x)
                    .collect(),
            );
    }
    // Plane stress has not been compared with a solver, and does not change J.
    let j = run
        .ask(json!({"set": {"nodes": model.crack.front}, "analysis":
        {"kind": "sharp_crack", "of": "front", "is_plane_stress": true, "rings": 6}}))
        .unwrap();
    let extension = table(
        &[("a", "mm")],
        wanted.iter().map(|row| vec![row[0]]).collect(),
    );
    let against = Series::against(&j, 0, &extension, 0).unwrap();
    for (tables, taken) in [
        (vec![j, extension], growth([0, 0], [1, 0])),
        (vec![against], growth([0, 1], [0, 0])),
    ] {
        let found = &ask(&question(tables, taken)).unwrap()[0];
        near(&[single(found, "JIc").unwrap()], &[truth()], 1e-3);
        // What is not yet known of J stays with JIc.
        assert_eq!(found.status, Status::Trial);
        assert!(found
            .reasons
            .iter()
            .any(|text| text.starts_with("J and K of Studio")));
    }
}

/// The window offers these.
#[test]
fn the_units_of_the_window_are_known() {
    use crate::analysis::units::{is_known, Kind::*};
    for (kinds, units) in [
        (&[Length, Displacement][..], &["mm", "cm", "m", "um"][..]),
        (&[Force], &["N", "kN", "MN"]),
        (&[Release], &["kJ/m2", "kJ/m²", "N/mm", "J/m2", "MPa mm"]),
        (&[Stress, Modulus], &["MPa", "GPa", "kPa", "Pa"]),
    ] {
        for kind in kinds {
            assert!(
                units.iter().all(|unit| is_known(*kind, Some(unit))),
                "{kind:?}"
            );
        }
    }
}
