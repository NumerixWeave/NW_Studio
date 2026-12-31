//! Regions and node sets from a flat Abaqus input file.
//!
//! Only what can be read in one way is taken. A file with parts, included files or generated nodes
//! gives nothing. The caller compares the elements with those of the run before it believes the rest.

use std::collections::{BTreeMap, HashMap};

/// Members of all sets together.
const MOST_MEMBERS: usize = 5_000_000;
const MOST_SETS: usize = 1000;
const MOST_NAME: usize = 200;
/// These build the mesh or its sets in ways that are not followed here.
const OTHER_WAYS: [&str; 13] = [
    "INCLUDE",
    "PART",
    "ASSEMBLY",
    "INSTANCE",
    "SYSTEM",
    "NGEN",
    "NFILL",
    "NCOPY",
    "NMAP",
    "ELGEN",
    "ELCOPY",
    "PARAMETER",
    "SYMMETRICMODELGENERATION",
];

#[derive(Debug, Default, PartialEq)]
pub struct Sets {
    /// Where the nodes are, in the unit of the file.
    pub nodes: Vec<[f64; 3]>,
    /// Nodes of each element.
    pub nodes_each: usize,
    /// The nodes of all volume elements, in the order of the file.
    pub connectivity: Vec<i32>,
    /// For each element. `None` where the sets do not say it, or not for each element once.
    pub regions: Option<Vec<i64>>,
    /// The name of the element set of each region.
    pub region_names: BTreeMap<i64, String>,
    pub node_sets: BTreeMap<String, Vec<i64>>,
}

struct Set {
    /// As the file first writes it.
    name: String,
    members: Vec<u64>,
    /// The set has a keyword of its own.
    is_listed: bool,
    /// It is named in the keyword of its elements or nodes.
    is_of_mesh: bool,
}

/// In the order of the file, and found by the name in capitals.
#[derive(Default)]
struct Group {
    sets: Vec<Set>,
    by_name: HashMap<String, usize>,
}

enum Mode {
    Skip,
    Nodes(Option<usize>),
    /// Nodes of each element, and the set.
    Elements(usize, Option<usize>),
    /// Whether these are nodes, the set, and whether each line has a first, a last and a step.
    Members(bool, usize, bool),
}

fn key(name: &str) -> String {
    let capitals = name.chars().filter(|c| !c.is_whitespace());
    capitals.flat_map(char::to_uppercase).collect()
}

impl Group {
    fn set(&mut self, name: &str, is_listed: bool) -> Option<usize> {
        if name.is_empty() || name.contains('"') || name.len() > MOST_NAME {
            return None;
        }
        let next = self.sets.len();
        let at = *self.by_name.entry(key(name)).or_insert(next);
        if at == next {
            self.sets.push(Set {
                name: name.into(),
                members: Vec::new(),
                is_listed: false,
                is_of_mesh: false,
            });
        }
        self.sets[at].is_listed |= is_listed;
        self.sets[at].is_of_mesh |= !is_listed;
        (self.sets.len() <= MOST_SETS).then_some(at)
    }
}

/// How many nodes a volume element of this type has.
fn volume_nodes(kind: &str) -> Option<usize> {
    let digits = kind.strip_prefix("C3D").or(kind.strip_prefix("DC3D"))?;
    let end = digits.find(|c: char| !c.is_ascii_digit());
    let count = digits[..end.unwrap_or(digits.len())].parse().ok()?;
    [4, 6, 8, 10, 20].contains(&count).then_some(count)
}

/// The number in the name of a set, as TiFEM reads it.
fn region_number(name: &str) -> Option<i64> {
    let name = name.trim().to_ascii_lowercase();
    if let Ok(number) = name.parse() {
        return Some(number);
    }
    let kinds = ["region", "physical", "surface", "volume"];
    let rest = kinds.iter().find_map(|kind| name.strip_prefix(kind))?;
    let rest = rest.strip_prefix(['_', ' '])?;
    let end = rest.find(|c: char| !c.is_ascii_digit());
    rest[..end.unwrap_or(rest.len())].parse().ok()
}

/// A coordinate that is left out is 0. Fortran writes the exponent with a D.
fn coordinate(text: &str) -> Option<f64> {
    match text {
        "" => Some(0.0),
        _ => text.replace(['d', 'D'], "e").parse().ok(),
    }
}

/// `None` for a file that says something in a way that is not followed here.
pub fn read(text: &str) -> Option<Sets> {
    let mut nodes: HashMap<u64, i64> = HashMap::new();
    let mut places: Vec<[f64; 3]> = Vec::new();
    let mut volumes: HashMap<u64, usize> = HashMap::new();
    let mut connectivity = Vec::new();
    let mut nodes_each = None;
    let (mut node_sets, mut element_sets) = (Group::default(), Group::default());
    let mut mode = Mode::Skip;
    let mut element: Vec<u64> = Vec::new();
    let mut members = 0;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("**") {
            continue;
        }
        if let Some(keyword) = line.strip_prefix('*') {
            if line.ends_with(',') || !element.is_empty() {
                return None;
            }
            let mut parts = keyword.split(',');
            let name = key(parts.next()?);
            let parts: Vec<(String, &str)> = parts
                .map(|part| part.split_once('=').unwrap_or((part, "")))
                .map(|(name, value)| (key(name), value.trim()))
                .collect();
            if OTHER_WAYS.contains(&name.as_str()) {
                return None;
            }
            let value = |wanted: &str| {
                (parts.iter().find(|(name, _)| name == wanted)).map(|(_, value)| *value)
            };
            let is_mesh = ["NODE", "ELEMENT", "NSET", "ELSET"].contains(&name.as_str());
            let others = ["INPUT", "INSTANCE", "UNSORTED", "SYSTEM"];
            if is_mesh && others.iter().any(|other| value(other).is_some()) {
                return None;
            }
            mode = match name.as_str() {
                "NODE" => match value("NSET") {
                    Some(name) => Mode::Nodes(Some(node_sets.set(name, false)?)),
                    None => Mode::Nodes(None),
                },
                "ELEMENT" => {
                    let set = match value("ELSET") {
                        Some(name) => Some(element_sets.set(name, false)?),
                        None => None,
                    };
                    match volume_nodes(&key(value("TYPE")?)) {
                        Some(count) if *nodes_each.get_or_insert(count) == count => {
                            Mode::Elements(count, set)
                        }
                        Some(_) => return None,
                        // A face or a line takes no part in a region.
                        None => Mode::Skip,
                    }
                }
                "NSET" | "ELSET" => {
                    let is_nodes = name == "NSET";
                    let group = match is_nodes {
                        true => &mut node_sets,
                        false => &mut element_sets,
                    };
                    let set = group.set(value(&name)?, true)?;
                    Mode::Members(is_nodes, set, value("GENERATE").is_some())
                }
                _ => Mode::Skip,
            };
            continue;
        }
        let mut all = line.split(',').map(str::trim);
        if let Mode::Nodes(set) = &mode {
            let label = all.next()?.parse().ok()?;
            let mut place = [0.0; 3];
            for (number, text) in place.iter_mut().zip(all) {
                *number = coordinate(text)?;
            }
            if nodes.insert(label, places.len() as i64).is_some() {
                return None;
            }
            places.push(place);
            if let Some(set) = set {
                node_sets.sets[*set].members.push(label);
                members += 1;
            }
            if members > MOST_MEMBERS {
                return None;
            }
            continue;
        }
        let fields = all.filter(|x| !x.is_empty());
        match &mode {
            Mode::Skip | Mode::Nodes(_) => {}
            Mode::Elements(count, set) => {
                for field in fields {
                    element.push(field.parse().ok()?);
                }
                if element.len() < count + 1 {
                    continue;
                }
                let label = element[0];
                let row = volumes.len();
                if element.len() > count + 1 || volumes.insert(label, row).is_some() {
                    return None;
                }
                connectivity.extend(&element[1..]);
                if let Some(set) = set {
                    element_sets.sets[*set].members.push(label);
                    members += 1;
                }
                element.clear();
            }
            Mode::Members(is_nodes, set, is_range) => {
                let group = match is_nodes {
                    true => &mut node_sets,
                    false => &mut element_sets,
                };
                if *is_range {
                    let numbers: Option<Vec<u64>> = fields.map(|x| x.parse().ok()).collect();
                    let (first, last, step) = match numbers?[..] {
                        [first, last] => (first, last, 1),
                        [first, last, step] => (first, last, step),
                        _ => return None,
                    };
                    let is_whole = step > 0 && first <= last && (last - first) % step == 0;
                    if !is_whole || (last - first) / step > MOST_MEMBERS as u64 {
                        return None;
                    }
                    members += ((last - first) / step) as usize + 1;
                    if members <= MOST_MEMBERS {
                        let range = (first..=last).step_by(usize::try_from(step).ok()?);
                        group.sets[*set].members.extend(range);
                    }
                } else {
                    for field in fields {
                        if let Ok(label) = field.parse() {
                            group.sets[*set].members.push(label);
                            members += 1;
                            continue;
                        }
                        let other = *group.by_name.get(&key(field))?;
                        members += group.sets[other].members.len();
                        if members <= MOST_MEMBERS {
                            let more = group.sets[other].members.clone();
                            group.sets[*set].members.extend(more);
                        }
                    }
                }
            }
        }
        if members > MOST_MEMBERS {
            return None;
        }
    }
    if !element.is_empty() || volumes.is_empty() {
        return None;
    }
    let row = |label: &u64| nodes.get(label).copied();
    let connectivity: Option<Vec<i32>> = (connectivity.iter())
        .map(|label| i32::try_from(row(label)?).ok())
        .collect();
    let mut found = BTreeMap::new();
    for set in node_sets.sets {
        let rows: Option<Vec<i64>> = set.members.iter().map(row).collect();
        let mut rows = rows?;
        rows.sort_unstable();
        rows.dedup();
        if !rows.is_empty() {
            found.insert(set.name, rows);
        }
    }
    let (regions, region_names) = regions(&element_sets.sets, &volumes).unzip();
    Some(Sets {
        nodes: places,
        nodes_each: nodes_each?,
        connectivity: connectivity?,
        regions,
        region_names: region_names.unwrap_or_default(),
        node_sets: found,
    })
}

/// The numbers are those in the names. Without any in the names, TiFEM counts the sets in the order
/// of the file; where some come from the elements and some from lists of their own, or one from both,
/// that order is not followed here.
fn regions(
    sets: &[Set],
    volumes: &HashMap<u64, usize>,
) -> Option<(Vec<i64>, BTreeMap<i64, String>)> {
    let with_volumes: Vec<&Set> = (sets.iter())
        .filter(|set| set.members.iter().any(|label| volumes.contains_key(label)))
        .collect();
    let named: Vec<Option<i64>> = (with_volumes.iter())
        .map(|set| region_number(&set.name))
        .collect();
    let has_none = named.iter().all(Option::is_none);
    let is_one_way = with_volumes.iter().all(|set| !set.is_listed)
        || with_volumes.iter().all(|set| !set.is_of_mesh);
    let numbers: Vec<i64> = match has_none && is_one_way {
        true => (0..with_volumes.len() as i64).collect(),
        false => named.into_iter().collect::<Option<_>>()?,
    };
    let mut all: Vec<Option<i64>> = vec![None; volumes.len()];
    for (at, (set, number)) in with_volumes.iter().zip(&numbers).enumerate() {
        if *number < 0 || i32::try_from(*number).is_err() || numbers[..at].contains(number) {
            return None;
        }
        for row in set.members.iter().filter_map(|label| volumes.get(label)) {
            if all[*row].replace(*number).is_some_and(|old| old != *number) {
                return None;
            }
        }
    }
    let names = with_volumes.iter().map(|set| set.name.clone());
    let names = numbers.iter().copied().zip(names).collect();
    Some((all.into_iter().collect::<Option<_>>()?, names))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "*HEADING\n a, b\n*NODE, NSET=ALL\n1, 0,0,0\n2, 1,0,0\n3, 0,1,0\n4, 0,0,1\n\
                       10, 1,1,1\n** a comment\n*Element, type=C3D4, elset=Matrix\n7, 1,2,3,4\n\
                       *ELEMENT, TYPE=C3D4, ELSET=Fibre\n9, 2,3,\n4,10\n*ELEMENT, TYPE=S3, ELSET=Skin\n\
                       20, 1,2,3\n*NSET, NSET=bottom\n1, 2\n3\n*NSET, NSET=some, GENERATE\n1, 3, 2\n\
                       *NSET, NSET=both\nBOTTOM, 10\n*BOUNDARY\nbottom, 1, 3\n";

    #[test]
    fn regions_and_sets_are_rows_of_the_mesh() {
        let sets = read(TWO).unwrap();
        assert_eq!(sets.nodes.len(), 5);
        assert_eq!((sets.nodes[4], sets.nodes_each), ([1.; 3], 4));
        let other = TWO.replace("10, 1,1,1", "10, 1.5D+01,,-2e0");
        assert_eq!(read(&other).unwrap().nodes[4], [15., 0., -2.]);
        assert_eq!(read(&TWO.replace("10, 1,1,1", "10, 1,x,1")), None);
        assert_eq!(sets.connectivity, [0, 1, 2, 3, 1, 2, 3, 4]);
        assert_eq!(sets.regions, Some(vec![0, 1]));
        let names = [(0, "Matrix".to_string()), (1, "Fibre".into())];
        assert_eq!(sets.region_names, BTreeMap::from(names));
        assert_eq!(sets.node_sets["bottom"], [0, 1, 2]);
        assert_eq!(sets.node_sets["some"], [0, 2]);
        assert_eq!(sets.node_sets["both"], [0, 1, 2, 4]);
    }

    #[test]
    fn numbers_in_names_are_the_regions() {
        let text = TWO.replace("Matrix", "region_5").replace("Fibre", "12");
        assert_eq!(read(&text).unwrap().regions, Some(vec![5, 12]));
        // One name with a number and one without: which number the other has is not sure.
        let text = TWO.replace("Matrix", "region_5");
        assert_eq!(read(&text).unwrap().regions, None);
        // An element in two sets, or in none.
        let text = format!("{TWO}*ELSET, ELSET=ALL\n7, 9\n");
        assert_eq!(read(&text).unwrap().regions, None);
        let text = TWO.replace(", ELSET=Fibre", "");
        assert_eq!(read(&text).unwrap().regions, None);
        // A set of elements that a list names again moves in the order that TiFEM counts.
        let text = format!("{TWO}*ELSET, ELSET=Fibre\n9\n");
        assert_eq!(read(&text).unwrap().regions, None);
        let text = text.replace("Matrix", "region_5").replace("Fibre", "12");
        assert_eq!(read(&text).unwrap().regions, Some(vec![5, 12]));
    }

    #[test]
    fn what_is_not_followed_gives_nothing() {
        for (from, to) in [
            ("*HEADING", "*PART, NAME=P"),
            ("*HEADING", "*INCLUDE, INPUT=/etc/passwd"),
            ("*NODE, NSET=ALL", "*NODE, INPUT=nodes.txt"),
            ("10, 1,1,1", "4, 1,1,1"),
            ("9, 2,3,", "7, 2,3,"),
            ("4,10\n", "4\n"),
            ("4,10\n", "4,11\n"),
            ("1, 3, 2\n", "1, 4, 2\n"),
            ("1, 3, 2\n", "1, 18446744073709551615, 1\n"),
            ("1, 3, 2\n", "1, 3, 0\n"),
            ("BOTTOM, 10", "missing, 10"),
            ("NSET=both", "NSET=\"both\""),
            ("*NSET, NSET=both", "*NSET, NSET=both,"),
            ("*NSET, NSET=both", "*NSET"),
        ] {
            let text = TWO.replace(from, to);
            assert_ne!(text, TWO);
            assert_eq!(read(&text), None, "{to}");
        }
        assert_eq!(read(""), None);
        assert_eq!(read("1, 2\n\u{0}*"), None);
    }

    #[test]
    fn sets_of_sets_do_not_fill_the_memory() {
        let mut text = String::from("*NODE\n1, 0,0,0\n*NSET, NSET=s0\n1, 1, 1, 1\n");
        for n in 1..60 {
            let before = n - 1;
            text += &format!("*NSET, NSET=s{n}\ns{before}, s{before}, s{before}, s{before}\n");
        }
        assert_eq!(read(&text), None);
    }
}
