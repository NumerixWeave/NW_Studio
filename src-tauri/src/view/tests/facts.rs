use super::*;
use crate::view::facts::{Analysis, Integration, Law};

#[test]
fn a_run_opens_whatever_the_index_says_beyond_its_arrays() {
    let run = Run::new();
    let with = |change: &dyn Fn(&mut Value)| {
        let mut shape = block(&run, 1, 12);
        change(&mut shape);
        run.index(("mesh", shape), json!([])).unwrap()
    };
    let materials = |materials: Value| with(&|mesh| mesh["materials"] = materials.clone());
    let results = materials(
        json!([{"region": 3, "density": 1, "law": "von_mises", "later": 1},
        {"region": 4, "law": "johnson_cook", "has_damage": null}, {"region": 1.5}]),
    );
    let [first, second, third] = &mesh(&results).materials[..] else {
        panic!("not three materials")
    };
    assert_eq!(first.as_ref().unwrap().law, Some(Law::VonMises));
    let law = Law::Unknown("johnson_cook".into());
    assert_eq!(second.as_ref().unwrap().law, Some(law));
    assert!(third.as_ref().unwrap_err().contains("1.5"));
    assert_eq!(results.analysis, None);
    assert_eq!(mesh(&results).cells[0].formulation, None);
    for odd in [
        json!([{"density": 0}, {"poissons_ratio": 0.5}, {"youngs_modulus": -1}]),
        json!([{"region": 1}, {"region": 1}]),
        json!({"region": 1}),
        json!("steel"),
        Value::Null,
    ] {
        materials(odd);
    }
    let formulation = |given: Value| {
        let results = with(&|mesh| mesh["cells"][0]["formulation"] = given.clone());
        mesh(&results).cells[0].formulation.clone().unwrap()
    };
    let found = formulation(json!({"integration": "reduced", "f_bar": false})).unwrap();
    assert_eq!(found.integration, Some(Integration::Reduced));
    assert_eq!((found.f_bar, found.hourglass_control), (Some(false), None));
    let problem = formulation(json!({"integration": "selective"})).unwrap_err();
    assert!(problem.contains("selective"), "{problem}");

    let mut index: Value =
        serde_json::from_str(&std::fs::read_to_string(run.path().join(INDEX)).unwrap()).unwrap();
    let mut analysis = |kind: &str| {
        index["analysis"] = kind.into();
        std::fs::write(run.path().join(INDEX), index.to_string()).unwrap();
        Results::open(run.path()).unwrap().analysis.unwrap()
    };
    assert_eq!(analysis("dynamic"), Ok(Analysis::Dynamic));
    assert!(analysis("quasi_static")
        .unwrap_err()
        .contains("quasi_static"));
}

#[test]
fn a_run_opens_with_fields_that_are_not_what_they_are_named() {
    let run = Run::new();
    let field = |name: &str, shape: &[usize]| {
        let count = shape.iter().product();
        let more = json!({"at": "node", "quantity": "velocity"});
        with(run.floats(name, shape, vec![0.; count]), more)
    };
    let steps =
        json!([{"step": 0, "fields": {"a": field("a", &[8, 3]), "b": field("b", &[8, 2])}}]);
    assert!(run.index(("mesh", block(&run, 1, 12)), steps).is_ok());
}
