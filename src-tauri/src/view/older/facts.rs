//! What the configuration of TiFEM says beyond the arrays, in the words of [`crate::view::facts`].
//!
//! Forces and energies are computed from it, so it is named only where every version that knew the
//! key meant the same. The configuration names no units. Its constants are in those of the stress, so
//! they are written without one.

use super::*;

const MECHANICS: [&str; 2] = ["physics", "mechanics"];
/// Isotropic hardening after von Mises, on linear elasticity.
const VON_MISES: [&str; 4] = [
    "JohnsonCook",
    "PowerLawModel",
    "PowerLawSimp",
    "VoceHardening",
];
/// The parts of a material whose meaning is known here. With any other one, such as damage, an
/// orientation or an equation of state, the material is another one than it seems. Heat changes the
/// yield stress and the strain, but not the elastic constants.
const PARTS: [&str; 10] = [
    "id",
    "regions",
    "type",
    "Physical",
    "Elastic",
    "Plastic",
    "Thermal",
    "yield_scatter_std",
    "yield_scatter_halfwidth",
    "yield_scatter_seed",
];

pub(super) fn analysis(config: &Config) -> Option<&'static str> {
    let of = |key: &'static str| config.text(&[MECHANICS[0], MECHANICS[1], key]);
    if of("enabled").is_some_and(|text| !text.eq_ignore_ascii_case("true")) {
        return None;
    }
    match of("analysis_type")? {
        "quasi_static" => Some("static"),
        "explicit_dynamic" | "implicit_dynamic" => Some("dynamic"),
        _ => None,
    }
}

/// `is_late` when the version that ran is known to have all keys, so that one that is left out has its
/// default. An element of the user can do anything.
pub(super) fn formulation(
    config: &Config,
    vtk_type: u8,
    points: usize,
    is_late: bool,
) -> Option<Value> {
    let of = |key: &'static str| config.text(&["mesh", key]);
    config.text(&["mesh", "element_type"])?;
    if !matches!(vtk_type, 10 | 12) || of("table_element").is_some_and(|name| !is_none(name)) {
        return None;
    }
    let is_brick = vtk_type == 12;
    let left_out = |key: &'static str| is_late && !config.has(&["mesh", key]);
    let mut found = Map::new();
    match (of("integration"), points) {
        (Some("full"), 8) if is_brick => found.insert("integration".into(), json!("full")),
        (Some("reduced"), 1) if is_brick => found.insert("integration".into(), json!("reduced")),
        _ => None,
    };
    let has_control = match of("hourglass_control") {
        Some("none") => Some(false),
        Some("deviatoric_fluctuation") => Some(true),
        _ => left_out("hourglass_control").then_some(false),
    };
    if let Some(has) = has_control.filter(|_| is_brick) {
        found.insert("hourglass_control".into(), json!(has));
    }
    let is_f_bar = match of("volumetric") {
        Some("standard") => Some(false),
        Some("fbar") => Some(true),
        _ => left_out("volumetric").then_some(false),
    };
    if let Some(is) = is_f_bar {
        found.insert("f_bar".into(), json!(is));
    }
    (!found.is_empty()).then_some(Value::Object(found))
}

/// The materials for the regions of the index, which are numbered as in the configuration. Without
/// regions only a single material is sure to be that of the mesh.
pub(super) fn materials(config: &Config, regions: Option<&BTreeSet<i64>>) -> Vec<Value> {
    let damage = ["physics", "damage"];
    let is_off = config.text(&["physics", "damage", "enabled"]);
    let is_off = is_off.is_some_and(|text| text.eq_ignore_ascii_case("false"));
    if config.has(&damage) && !config.text(&damage).is_some_and(is_none) && !is_off {
        // Which materials it softens was not always said beside them.
        return Vec::new();
    }
    let cards = config.items(&["materials"]).unwrap_or_default();
    let mut taken: BTreeSet<i64> = BTreeSet::new();
    let mut all = Vec::new();
    for card in &cards {
        // Without the numbers of one card, another could be for the same region.
        let Some(own) = regions_of(card) else {
            return Vec::new();
        };
        if !own.iter().all(|region| taken.insert(*region)) {
            return Vec::new();
        }
        let Some(material) = material(card) else {
            continue;
        };
        match regions {
            None if cards.len() == 1 => all.push(material),
            None => {}
            Some(regions) => all.extend(own.intersection(regions).map(|region| {
                let mut material = material.clone();
                material["region"] = json!(region);
                material
            })),
        }
    }
    all
}

fn regions_of(card: &Config) -> Option<BTreeSet<i64>> {
    let numbers = card.numbers(&["regions"])?;
    let whole = |x: &f64| (x.fract() == 0. && x.abs() < 1e9).then_some(*x as i64);
    numbers.iter().map(whole).collect()
}

/// `None` for a material that is not surely known in all that counts.
fn material(card: &Config) -> Option<Value> {
    let parts = card.keys(&[])?;
    if parts.iter().any(|part| !PARTS.contains(part)) {
        return None;
    }
    let elastic = card.keys(&["Elastic"])?;
    let is_plain = |key: &&str| ["model", "E", "nu", "rho"].contains(key);
    if !elastic.iter().all(is_plain) {
        return None;
    }
    if elastic.contains(&"model") && card.text(&["Elastic", "model"]) != Some("isotropic") {
        return None;
    }
    let law = match (card.text(&["type"])?, parts.contains(&"Plastic")) {
        ("Elastic", false) => "elastic",
        (name, true) if VON_MISES.contains(&name) => "von_mises",
        _ => return None,
    };
    let modulus = card.number(&["Elastic", "E"]);
    let ratio = card.number(&["Elastic", "nu"]);
    let mut material = json!({
        "youngs_modulus": modulus.filter(|x| crate::view::facts::is_modulus(*x))?,
        "poissons_ratio": ratio.filter(|x| crate::view::facts::is_ratio(*x))?,
        "law": law,
    });
    if law == "von_mises" {
        material["has_kinematic_hardening"] = json!(false);
    }
    // Both places are allowed. Where they differ, versions did not take the same one.
    let densities = [["Physical", "rho"], ["Elastic", "rho"]];
    let mut densities = densities.iter().filter_map(|path| card.number(path));
    if let Some(density) = densities.next().filter(|x| x.is_finite() && *x > 0.) {
        if densities.all(|other| other == density) {
            material["density"] = json!(density);
        }
    }
    Some(material)
}
