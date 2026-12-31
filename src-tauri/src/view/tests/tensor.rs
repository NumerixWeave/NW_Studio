use super::*;
use crate::view::field::Over;
use crate::view::tensor::{invariants, mises, what_is_missing, Choice, Invariant};

const ALL: [Invariant; 14] = [
    Invariant::LargestPrincipal,
    Invariant::MiddlePrincipal,
    Invariant::SmallestPrincipal,
    Invariant::Tresca,
    Invariant::LargestShear,
    Invariant::MeanStress,
    Invariant::Pressure,
    Invariant::SignedMises,
    Invariant::Triaxiality,
    Invariant::LodeParameter,
    Invariant::OctahedralShear,
    Invariant::J2,
    Invariant::J3,
    Invariant::EquivalentStrain,
];

fn is_near(found: f64, truth: f64, tolerance: f64, what: impl std::fmt::Debug) {
    let off = (found - truth).abs();
    assert!(off <= tolerance, "{what:?}: {found}, not {truth}");
}

#[test]
fn random_tensors_have_the_values_of_another_program() {
    // From NumPy: eigenvalues of a general solver, and the definitions with s:s and det s.
    #[rustfmt::skip]
    let known: [([f64; 6], [f64; 14]); 3] = [
        ([0.0012301533574825742, -0.45467078517172255, -0.49220651855132963, -0.29592315062440216, 0.17428434527903558, -0.10699712638238955],
         [0.19154731937684777, -0.45794881694000467, -0.6792456528024124, 0.8707929721792602, 0.4353964860896301, -0.3152157167885232, 0.3152157167885232, -0.7839317320564406, -0.40209587633560506, 0.5283139428239627, 0.3695489624829498, 0.20484965350833703, 0.026330962074179575, 0.5226211547042937]),
        ([-31.02374499099702, -46.52340223541023, -22.88078805201091, 14.881407479577419, -34.33665924370889, 26.304755065458714],
         [7.2903979804363175, -22.391200383970418, -85.32713287488403, 92.61753085532035, 46.30876542766018, -33.475978426139385, 33.475978426139385, -81.91439403945748, -0.40867028095226204, -0.39038022149134943, 38.6148156680582, 2236.655983617169, -23430.822915009165, 54.609596026304985]),
        ([-0.0005386928958466366, -0.00047775327603393066, -0.0008075346753318965, -0.0007893183554532328, 4.11897726647196e-05, -0.0003477641267111459],
         [0.00034689844210298784, -0.0007811590093498025, -0.0013897202799656489, 0.0017366187220686368, 0.0008683093610343184, -0.0006079936157374879, 0.0006079936157374879, -0.0015262216450619226, -0.3983652162873238, 0.3266294189333987, 0.0007194677832113157, 7.76450836618507e-07, 1.2926183334559176e-10, 0.0010174810967079483]),
    ];
    for (six, truths) in known {
        for (which, truth) in ALL.into_iter().zip(truths) {
            is_near(which.of(six), truth, 1e-11 * truth.abs(), which);
        }
    }
}

#[test]
fn known_states_of_stress_have_their_known_numbers() {
    use Invariant::*;
    let third = 1.0 / 3.0;
    let states = [
        // Uniaxial tension and compression.
        (
            [90., 0., 0., 0., 0., 0.],
            [90., 0., 0., 90., 90., third, 1.],
        ),
        (
            [0., -90., 0., 0., 0., 0.],
            [0., 0., -90., 90., -90., -third, -1.],
        ),
        // Pure shear.
        (
            [0., 0., 0., 0., 50., 0.],
            [50., 0., -50., 100., 50. * 3_f64.sqrt(), 0., 0.],
        ),
        // Principal values 3, 1 and 0.
        (
            [1., 3., 0., 0., 0., 0.],
            [
                3.,
                1.,
                0.,
                3.,
                7_f64.sqrt(),
                4. / 3. / 7_f64.sqrt(),
                1. - 2. / std::f64::consts::PI * (10. / 7_f64.powf(1.5)).acos(),
            ],
        ),
    ];
    let named = [
        LargestPrincipal,
        MiddlePrincipal,
        SmallestPrincipal,
        Tresca,
        SignedMises,
        Triaxiality,
        LodeParameter,
    ];
    for (six, truths) in states {
        for (which, truth) in named.into_iter().zip(truths) {
            // The arc cosine has no more digits near 1.
            is_near(which.of(six), truth, 1e-7 * truth.abs().max(1e-7), which);
        }
    }
    is_near(
        LargestShear.of([0., 0., 0., 7., 0., 0.]),
        7.,
        1e-14,
        "shear",
    );
}

/// `six` seen from axes that are turned about two of them.
fn turned(six: [f64; 6]) -> [f64; 6] {
    let [xx, yy, zz, xy, yz, xz] = six;
    let mut tensor = [[xx, xy, xz], [xy, yy, yz], [xz, yz, zz]];
    for (p, q, angle) in [(0, 1, 0.7_f64), (1, 2, -1.1)] {
        let (sine, cosine) = angle.sin_cos();
        for row in &mut tensor {
            (row[p], row[q]) = (
                cosine * row[p] - sine * row[q],
                sine * row[p] + cosine * row[q],
            );
        }
        let (a, b) = (tensor[p], tensor[q]);
        for i in 0..3 {
            tensor[p][i] = cosine * a[i] - sine * b[i];
            tensor[q][i] = sine * a[i] + cosine * b[i];
        }
    }
    let [a, b, c] = tensor;
    [a[0], b[1], c[2], a[1], b[2], a[2]]
}

#[test]
fn turned_axes_change_nothing_also_for_principal_values_that_are_almost_equal() {
    let six = [120., -40., 15., 33., -8., 21.];
    for which in ALL {
        let truth = which.of(six);
        is_near(which.of(turned(six)), truth, 1e-12 * truth.abs(), which);
    }
    for truths in [
        [2., 2., 2.],
        [2., 2., -1.],
        [1. + 1e-9, 1., 1. - 1e-9],
        [1e-9, 0., -1e-9],
        [1e12, 1., 1.],
    ] {
        let six = turned([truths[1], truths[0], truths[2], 0., 0., 0.]);
        let most = truths[0].max(1e-9);
        for (which, truth) in ALL.into_iter().zip(truths) {
            is_near(which.of(six), truth, 1e-14 * most, truths);
        }
    }
}

#[test]
fn a_ratio_without_an_equivalent_stress_is_no_number() {
    let rounding = 1.0 + f64::from(f32::EPSILON);
    let states = [
        [0.; 6],
        [-80., -80., -80., 0., 0., 0.],
        [-80. * rounding, -80., -80., 0., 0., 0.],
        [f64::NAN, 1., 2., 0., 0., 0.],
    ];
    for six in states {
        assert!(Invariant::Triaxiality.of(six).is_nan(), "{six:?}");
        assert!(Invariant::LodeParameter.of(six).is_nan(), "{six:?}");
    }
    assert!(Invariant::LargestPrincipal.of(states[3]).is_nan());
    is_near(
        Invariant::Triaxiality.of([1e4, 1e4, 1e4 + 1., 0., 0., 0.]),
        1e4,
        1.,
        "high",
    );
    assert_eq!(Invariant::Pressure.of(states[1]), 80.);
}

#[test]
fn a_tensor_with_a_missing_component_has_no_invariants() {
    for missing in 0..6 {
        let mut six = [1., 10., -5., 0., 0., 0.];
        six[missing] = f64::NAN;
        for which in ALL {
            let is_of_normals = matches!(which, Invariant::MeanStress | Invariant::Pressure);
            if missing < 3 || !is_of_normals {
                assert!(which.of(six).is_nan(), "{which:?} without {missing}");
            }
        }
    }
}

#[test]
fn a_tensor_whose_halves_differ_has_no_invariants() {
    let run = Run::new();
    let names = ["xx", "xy", "xz", "yx", "yy", "yz", "zx", "zy", "zz"];
    let turned = ["xx", "yx", "zx", "xy", "yy", "zy", "xz", "yz", "zz"];
    // The second element is symmetric but for rounding.
    let numbers = [
        [0., 0., 0., 100., 0., 0., 0., 0., 0.],
        [90., 7., 0., 7.0001, 0., 0., 0., 0., 0.],
    ];
    for names in [names, turned] {
        let mut mesh = block(&run, 1, 12);
        mesh["cells"][0]["shape"] = json!([2, 8]);
        run.whole("c", &[2, 8], (0..8).chain(0..8));
        mesh["cells"][0]["file"] = json!("c");
        let field = with(
            run.floats("t", &[2, 3, 3], numbers.into_iter().flatten()),
            json!({"at": "element", "components": names, "quantity": "stress", "measure": "PK1"}),
        );
        let steps = json!([{"step": 0, "fields": {"t": field}}]);
        let results = run.index(("mesh", mesh), steps).unwrap();
        for reduce in [Reduce::Mises, Reduce::Invariant(Invariant::Pressure)] {
            let found = results.values(0, "t", reduce).unwrap().numbers;
            assert!(found[0].is_nan() && found[1].is_finite(), "{found:?}");
            assert!(results.probe(0, "t", reduce, &[0]).unwrap().value.is_nan());
            let choice = Choice::new(reduce, &results.steps[0].fields["t"]);
            assert!(choice.about.contains("not symmetric"));
        }
    }
}

const NAMES: [&str; 6] = ["xx", "yy", "zz", "xy", "xz", "yz"];

/// One element with two points.
fn one(run: &Run, numbers: [f32; 12], more: Value) -> Results {
    let array = run.floats("t", &[1, 2, 6], numbers);
    let field = with(array, json!({"at": "point", "components": NAMES}));
    let step = json!({"step": 0, "fields": {"t": with(field, more)}});
    run.index(("mesh", block(run, 1, 12)), json!([step]))
        .unwrap()
}

#[test]
fn a_strain_needs_the_kind_of_its_shear_and_its_measure() {
    let run = Run::new();
    // F = [[1.1, 0.2, 0.05], [0, 0.9, -0.1], [0.03, 0, 1.2]], and E = (FᵀF - 1) / 2. NumPy gives
    // det F - 1 = 0.18605 and a trace of 0.2567.
    let green = [0.10545, -0.075, 0.22625, 0.11, 0.0455, -0.04];
    let twice = |numbers: [f32; 6]| -> [f32; 12] { std::array::from_fn(|n| numbers[n % 6]) };
    let value = |results: &Results, which| {
        let values = results.values(0, "t", Reduce::Invariant(which));
        values.map(|values| f64::from(values.numbers[0]))
    };
    let strain = |more: Value| with(json!({"quantity": "strain"}), more);

    let results = one(&run, twice(green), strain(json!({})));
    let field = &results.steps[0].fields["t"];
    assert_eq!(choices(field).len(), 6);
    assert!(what_is_missing(field)
        .unwrap()
        .contains("tensor or engineering"));
    assert!(value(&results, Invariant::EquivalentStrain).is_err());

    let tensor = json!({"shear": "tensor", "measure": "Green-Lagrange"});
    let results = one(&run, twice(green), strain(tensor));
    let field = &results.steps[0].fields["t"];
    assert_eq!(what_is_missing(field), None);
    is_near(
        value(&results, Invariant::VolumeChange).unwrap(),
        0.18605,
        1e-7,
        "J",
    );
    assert!(value(&results, Invariant::Trace).is_err());
    assert!(value(&results, Invariant::Pressure).is_err());
    assert!(results.values(0, "t", Reduce::Mises).is_err());
    let equivalent = value(&results, Invariant::EquivalentStrain).unwrap();
    let largest = value(&results, Invariant::LargestShearStrain).unwrap();

    let mut angles = green;
    for shear in &mut angles[3..] {
        *shear *= 2.;
    }
    let engineering = json!({"shear": "engineering", "measure": "small strain"});
    let results = one(&run, twice(angles), strain(engineering));
    is_near(
        value(&results, Invariant::EquivalentStrain).unwrap(),
        equivalent,
        1e-7,
        "e",
    );
    is_near(
        value(&results, Invariant::LargestShearStrain).unwrap(),
        largest,
        1e-7,
        "g",
    );
    is_near(
        value(&results, Invariant::Trace).unwrap(),
        0.2567,
        1e-7,
        "trace",
    );

    // In percent the small strain keeps its unit, and 1 % is not taken for 1.
    let percent =
        |measure: &str| strain(json!({"shear": "tensor", "measure": measure, "unit": "%"}));
    let results = one(&run, twice(green), percent("small strain"));
    let trace = Choice::new(
        Reduce::Invariant(Invariant::Trace),
        &results.steps[0].fields["t"],
    );
    assert_eq!(trace.unit.as_deref(), Some("%"));
    let results = one(&run, twice(green), percent("Green-Lagrange"));
    assert!(value(&results, Invariant::VolumeChange).is_err());
    let missing = what_is_missing(&results.steps[0].fields["t"]).unwrap();
    assert!(missing.contains("without a unit"));

    let results = one(&run, twice(green), strain(json!({"shear": "tensor"})));
    let field = &results.steps[0].fields["t"];
    assert!(what_is_missing(field).unwrap().contains("Green-Lagrange"));
    assert_eq!(invariants(field).len(), 5);
    // Simple shear by an angle of 0.02: gamma itself, and gamma / √3.
    is_near(
        Invariant::LargestShearStrain.of([0., 0., 0., 0.01, 0., 0.]),
        0.02,
        1e-15,
        "g",
    );
    let simple = Invariant::EquivalentStrain.of([0., 0., 0., 0.01, 0., 0.]);
    is_near(simple, 0.02 / 3_f64.sqrt(), 1e-15, "simple shear");
}

#[test]
fn only_a_named_stress_has_invariants_and_each_number_has_its_unit() {
    let run = Run::new();
    let results = one(&run, [1.; 12], json!({}));
    let field = &results.steps[0].fields["t"];
    assert_eq!(choices(field)[0], Reduce::Component(0));
    assert!(what_is_missing(field)
        .unwrap()
        .contains("a stress or a strain"));
    for more in [
        json!({"quantity": "stress", "measure": "first Piola-Kirchhoff"}),
        json!({"quantity": "strain", "measure": "deformation gradient", "shear": "tensor"}),
    ] {
        let results = one(&run, [1.; 12], more);
        let field = &results.steps[0].fields["t"];
        assert_eq!(choices(field).len(), 6);
        assert!(what_is_missing(field).unwrap().contains("not symmetric"));
    }

    let results = one(&run, [1.; 12], json!({"quantity": "stress", "unit": "MPa"}));
    let mut field = results.steps[0].fields["t"].clone();
    let all = choices(&field);
    assert_eq!((all[0], all.len()), (Reduce::Mises, 1 + 13 + 6));
    let unit = |field: &_, which| Choice::new(Reduce::Invariant(which), field).unit;
    assert_eq!(unit(&field, Invariant::Pressure).unwrap(), "MPa");
    assert_eq!(unit(&field, Invariant::Triaxiality).unwrap(), "");
    assert_eq!(unit(&field, Invariant::J2).unwrap(), "MPa²");
    field.unit = Some("N/mm^2".into());
    assert_eq!(unit(&field, Invariant::J3).unwrap(), "(N/mm^2)³");
    field.unit = None;
    assert_eq!(unit(&field, Invariant::J2), None);
    assert_eq!(unit(&field, Invariant::LodeParameter).unwrap(), "");
    // A title of a picture has room for so many letters.
    for reduce in all {
        assert!(Choice::new(reduce, &field).name.chars().count() <= 24);
    }
    let as_text = serde_json::to_value(Reduce::Invariant(Invariant::LargestPrincipal)).unwrap();
    assert_eq!(as_text, json!({"invariant": "largest_principal"}));
}

#[test]
fn an_element_shows_the_number_of_its_mean_or_the_ends_at_its_points() {
    let run = Run::new();
    // Tension at one point and compression at the other cancel in the mean, but for 10 in yy.
    let numbers = [100., 20., 0., 0., 0., 0., -100., 0., 0., 0., 0., 0.];
    let stress = json!({"quantity": "stress"});
    one(&run, numbers, stress.clone());
    let opened = Views::default().open(run.path()).unwrap();
    let wanted = |over| Wanted {
        over,
        ..serde_json::from_value(json!({
            "step": 0, "field": "t", "reduce": {"invariant": "pressure"}, "layer": null,
        }))
        .unwrap()
    };
    let ends = [Over::Mean, Over::Largest, Over::Smallest];
    for (over, truth) in ends.into_iter().zip([-10. / 3., 100. / 3., -40.]) {
        let numbers = opened.read_numbers(&wanted(over)).unwrap().numbers;
        assert!(numbers.iter().all(|x| *x == truth as f32));
        let probe = opened.probe(&wanted(over), &[0]).unwrap();
        is_near(probe.value, truth, 1e-12, over);
        let [least, most] = probe.at_points.unwrap();
        is_near(least, -40., 1e-12, "least");
        is_near(most, 100. / 3., 1e-12, "most");
    }

    // A point without a volume has no say.
    let mut mesh = block(&run, 1, 12);
    mesh["point_volumes"] = run.floats("volumes", &[1, 2], [1., 0.]);
    let array = run.floats("t", &[1, 2, 6], numbers);
    let field = with(
        array,
        with(json!({"at": "point", "components": NAMES}), stress),
    );
    let results = run.index(("mesh", mesh), json!([{"step": 0, "fields": {"t": field}}]));
    let probe = results.unwrap();
    let probe = probe.probe(0, "t", Reduce::Invariant(Invariant::Pressure), &[0]);
    assert_eq!(probe.unwrap().at_points, Some([-40.; 2]));
}

#[test]
fn recovered_components_come_before_the_invariant() {
    let run = Run::new();
    // Two elements side by side, one point each: xx falls along x, and yy is constant.
    let mesh = block(&run, 2, 12);
    let stress = (0..8).flat_map(|element| {
        let x = (element % 2) as f32;
        [300. - 200. * x, 60., 0., 0., 0., 0.]
    });
    let array = run.floats("t", &[8, 1, 6], stress);
    let about = json!({"at": "point", "components": NAMES, "quantity": "stress"});
    let steps = json!([{"step": 0, "fields": {"t": with(array, about)}}]);
    run.index(("mesh", mesh), steps).unwrap();
    let opened = Views::default().open(run.path()).unwrap();
    let wanted = |reduce: &str| -> Wanted {
        serde_json::from_value(json!({
            "step": 0, "field": "t", "reduce": {"invariant": reduce}, "layer": null, "recovered": true,
        }))
        .unwrap()
    };
    // The node in the middle: xx is 200 there, so the mean stress is 260 / 3.
    let node = opened.probe_recovered(&wanted("triaxiality"), 13).unwrap();
    let truth = 260. / 3. / mises([200., 60., 0., 0., 0., 0.]);
    is_near(node[0].value, truth, 1e-6, "node");
    let drawn = opened.read_numbers(&wanted("largest_principal")).unwrap();
    assert!(drawn.numbers.iter().all(|x| x.is_finite()));
    let refused = opened.read_numbers(&wanted("signed_mises")).err().unwrap();
    assert!(refused.contains("jumps"));
}

#[test]
fn blender_gets_the_name_and_the_unit_of_the_number() {
    let run = Run::new();
    one(&run, [3.; 12], json!({"quantity": "stress", "unit": "MPa"}));
    let opened = Views::default().open(run.path()).unwrap();
    for (reduce, component, unit) in [("triaxiality", "triaxiality", ""), ("j2", "J2", "MPa²")] {
        let folder = tempfile::tempdir().unwrap();
        let wanted = json!({
            "step": 0, "field": "t", "reduce": {"invariant": reduce}, "layer": null,
        });
        let wanted = serde_json::from_value(wanted).unwrap();
        crate::view::blender_cache::write(
            &opened,
            &wanted,
            None,
            &[0],
            false,
            folder.path(),
            |_| Ok(()),
        )
        .unwrap();
        let text = std::fs::read_to_string(folder.path().join("manifest.json")).unwrap();
        let manifest: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(manifest["component"], component);
        assert_eq!(manifest["field_unit"]["label"], unit);
        // Blender would call it the stress of von Mises.
        assert!(manifest.get("derived").is_none());
    }
}
