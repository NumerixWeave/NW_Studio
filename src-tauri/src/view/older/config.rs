//! Single values of the configuration that a run was started with.
//!
//! What a stress is depends on them, so a value counts only where the text leaves no doubt: plain
//! keys in blocks or in braces, each of them once. Everything else, such as an anchor, is as good as no
//! value.

/// The text of a configuration, or nothing where the run has none.
#[derive(Default)]
pub struct Config(pub Option<String>);

/// What follows a key: the rest of its line, and the lines below that belong to it.
type Found<'a> = (&'a str, Vec<&'a str>);

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// `None` when the key is not there, or there twice.
fn child<'a>(lines: &[&'a str], key: &str) -> Option<Found<'a>> {
    let level = indent(lines.first()?);
    let mut found = None;
    for (at, line) in lines.iter().enumerate() {
        let own = indent(line);
        if own < level || (own == level && line[own..].starts_with("<<")) {
            return None;
        }
        let rest = (own == level)
            .then(|| line[own..].strip_prefix(key)?.strip_prefix(':'))
            .flatten()
            .filter(|rest| rest.is_empty() || rest.starts_with(' '));
        let Some(rest) = rest else { continue };
        // The items of a list may stand as far left as its key.
        let belongs = |line: &&&str| {
            indent(line) > level || (indent(line) == level && line[level..].starts_with("- "))
        };
        let below = lines[at + 1..].iter().take_while(belongs).copied();
        if found.replace((rest, below.collect())).is_some() {
            return None;
        }
    }
    found
}

fn plain(value: &str) -> Option<&str> {
    let value = value.split(" #").next().unwrap_or_default().trim();
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote) {
            let inner = inner.strip_suffix(quote)?;
            return (!inner.contains([quote, '\\'])).then_some(inner);
        }
    }
    (!value.starts_with(['&', '*', '!', '|', '>', '{', '['])).then_some(value)
}

/// The parts of the inside of braces, between commas that are not in brackets themselves. `None` for
/// brackets that do not fit, and for quotes with one of these signs inside.
fn parts(inside: &str) -> Option<Vec<&str>> {
    let mut open = Vec::new();
    let mut all = Vec::new();
    let (mut start, mut quote) = (0, None);
    for (at, c) in inside.char_indices() {
        if let Some(mark) = quote {
            match c {
                _ if c == mark => quote = None,
                '{' | '}' | '[' | ']' | ',' | '#' | '\\' => return None,
                _ => {}
            }
            continue;
        }
        match c {
            '{' | '[' => open.push(c),
            '}' if open.pop() != Some('{') => return None,
            ']' if open.pop() != Some('[') => return None,
            '"' | '\'' => quote = Some(c),
            ',' if open.is_empty() => {
                all.push(&inside[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    all.push(&inside[start..]);
    (open.is_empty() && quote.is_none()).then_some(all)
}

/// Write a mapping in braces as lines of a block that is indented by `level`.
fn write_block(value: &str, level: usize, lines: &mut Vec<String>) -> Option<()> {
    let inside = value.strip_prefix('{')?.strip_suffix('}')?;
    for part in parts(inside)? {
        let (key, value) = part.split_once(':')?;
        let (key, value) = (key.trim(), value.strip_prefix(' ')?.trim());
        let is_name = |c: char| c.is_alphanumeric() || c == '_';
        if key.is_empty() || !key.chars().all(is_name) {
            return None;
        }
        write_value(&format!("{}{key}:", " ".repeat(level)), value, level, lines)?;
    }
    Some(())
}

/// The value of a key. A list of mappings becomes one with a line for each item.
fn write_value(start: &str, value: &str, level: usize, lines: &mut Vec<String>) -> Option<()> {
    if value.starts_with('{') {
        lines.push(start.into());
        return write_block(value, level + 2, lines);
    }
    if !value.contains(['{', '}']) {
        lines.push(format!("{start} {value}"));
        return Some(());
    }
    lines.push(start.into());
    for item in parts(value.strip_prefix('[')?.strip_suffix(']')?)? {
        write_item(&format!("{}- ", " ".repeat(level + 2)), item.trim(), lines)?;
    }
    Some(())
}

/// The first line has the mark of the item, which `start` ends with.
fn write_item(start: &str, value: &str, lines: &mut Vec<String>) -> Option<()> {
    let first = lines.len();
    write_block(value, start.len(), lines)?;
    lines[first].replace_range(..start.len(), start);
    Some(())
}

fn without_comment(line: &str) -> &str {
    line.split(" #").next().unwrap_or_default().trim_end()
}

/// More of them than of closing ones, outside of comments.
fn open_braces(line: &str) -> usize {
    if line.trim_start().starts_with('#') {
        return 0;
    }
    let count = |sign: char| without_comment(line).matches(sign).count();
    (count('{') + count('[')).saturating_sub(count('}') + count(']'))
}

/// The lines of a block for `key: {…}`, `key: [{…}]` or `- {…}`. `None` for every other line.
fn unfolded(line: &str) -> Option<Vec<String>> {
    if line.trim_start().starts_with('#') {
        return None;
    }
    let line = line.split(" #").next()?.trim_end();
    let at = line.find('{')?;
    let at = line.find('[').map_or(at, |list| at.min(list));
    let (start, inside) = line.split_at(at);
    let names = start.trim_start_matches([' ', '-']);
    let level = start.len() - names.len();
    let mut lines = Vec::new();
    if names.is_empty() {
        write_item(start, inside, &mut lines)?;
        return start.ends_with("- ").then_some(lines);
    }
    let key = names.strip_suffix(": ")?;
    let is_name = |c: char| c.is_alphanumeric() || c == '_';
    write_value(start.trim_end(), inside, level, &mut lines)?;
    key.chars().all(is_name).then_some(lines)
}

impl Config {
    /// People write short mappings in braces, and a run that was started by hand keeps their file.
    pub fn read(text: &str) -> Self {
        let mut all = String::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            // Braces that go on below. Where they never close, the lines stay as they are.
            let (mut whole, mut more) = (line.to_string(), lines.clone());
            while open_braces(&whole) > 0 {
                let Some(next) = more.next() else { break };
                let next = next.split(" #").next().unwrap_or_default().trim();
                if !next.starts_with('#') {
                    whole = format!("{} {next}", without_comment(&whole));
                }
            }
            match unfolded(&whole) {
                Some(block) => {
                    lines = more;
                    all += &block.join("\n");
                }
                None => all += line,
            }
            all.push('\n');
        }
        Self(Some(all))
    }

    fn find(&self, path: &[&str]) -> Option<Found<'_>> {
        let text = self.0.as_deref()?;
        let mut lines: Vec<&str> = text
            .lines()
            .map(str::trim_end)
            .filter(|line| !line.is_empty() && !line.trim_start().starts_with('#'))
            .collect();
        if lines.first()?.starts_with("---") {
            lines.remove(0);
        }
        // A second document, or a tab, whose width nobody knows.
        if (lines.iter()).any(|line| {
            line.starts_with("---") || line[..].trim_start_matches(' ').starts_with('\t')
        }) {
            return None;
        }
        let mut found = ("", lines);
        for key in path {
            if plain(found.0) != Some("") {
                return None;
            }
            found = child(&found.1, key)?;
        }
        Some(found)
    }

    /// The version that ran knew this key: the solvers refuse keys that they do not know.
    pub fn has(&self, path: &[&str]) -> bool {
        self.find(path).is_some()
    }

    /// A text or a number on one line. Empty for a key without a value.
    pub fn text(&self, path: &[&str]) -> Option<&str> {
        let (value, below) = self.find(path)?;
        below.is_empty().then(|| plain(value)).flatten()
    }

    pub fn number(&self, path: &[&str]) -> Option<f64> {
        self.text(path)?.parse().ok()
    }

    /// One number for all three axes, or a list of three.
    pub fn three(&self, path: &[&str]) -> Option<[f64; 3]> {
        match self.number(path) {
            Some(number) => Some([number; 3]),
            None => self.numbers(path)?.try_into().ok(),
        }
    }

    pub fn numbers(&self, path: &[&str]) -> Option<Vec<f64>> {
        let (value, below) = self.find(path)?;
        let number = |text: &str| plain(text)?.trim().parse::<f64>().ok();
        let value = value.split(" #").next().unwrap_or_default().trim();
        let list = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'));
        match list {
            Some(list) if below.is_empty() => list.split(',').map(number).collect(),
            None if value.is_empty() => (below.iter())
                .map(|line| number(line.trim_start().strip_prefix("- ")?))
                .collect(),
            _ => None,
        }
    }

    /// The items of a list, each as a text of its own.
    pub fn items(&self, path: &[&str]) -> Option<Vec<Self>> {
        let (value, below) = self.find(path)?;
        let level = indent(below.first()?);
        let mut items: Vec<String> = Vec::new();
        for line in below {
            let is_new = indent(line) == level;
            match (is_new, line[level..].strip_prefix("- ")) {
                (true, Some(rest)) => items.push(format!("{}  {rest}\n", &line[..level])),
                (true, None) => return None,
                (false, _) => *items.last_mut()? += &format!("{line}\n"),
            }
        }
        let items = items.into_iter().map(|item| Self(Some(item)));
        (plain(value) == Some("")).then(|| items.collect())
    }

    /// The keys of a block that have a value. `None` where not every line can be followed.
    pub fn keys(&self, path: &[&str]) -> Option<Vec<&str>> {
        let (value, below) = self.find(path)?;
        let level = indent(below.first()?);
        let mut keys = Vec::new();
        let own = (below.iter()).filter(|line| indent(line) <= level);
        for line in own {
            let key = line.get(level..)?.split(':').next()?;
            let is_name = key.chars().all(|c| c.is_alphanumeric() || c == '_');
            if key.is_empty() || !is_name {
                // An item of a list that stands as far left as its key.
                if line.trim_start().starts_with("- ") {
                    continue;
                }
                return None;
            }
            let (value, below) = child(&below, key)?;
            if !below.is_empty() || !super::is_none(plain(value).unwrap_or("?")) {
                keys.push(key);
            }
        }
        (plain(value) == Some("")).then_some(keys)
    }

    /// The word stands somewhere, except in a comment or in a key without a value.
    pub fn mentions(&self, word: &str) -> bool {
        self.0.iter().flat_map(|text| text.lines()).any(|line| {
            let line = line.split(" #").next().unwrap_or_default().trim();
            !line.starts_with('#')
                && !line.ends_with(": null")
                && line.to_lowercase().contains(word)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    const PATH: [&str; 3] = ["physics", "mechanics", "formulation"];

    fn config(text: &str) -> Config {
        Config::read(text)
    }

    #[test]
    fn a_value_is_found_by_its_whole_path() {
        let text = "---\n# a case\nname: 'formulation: x'\nsolver:\n  formulation: other\nphysics:\n  \
                    thermal:\n    enabled: false\n  mechanics:\n    formulation: \"small_strain\"  # as is\n    \
                    tl_tangent:\n";
        let config = config(text);
        assert_eq!(config.text(&PATH), Some("small_strain"));
        assert!(config.has(&["physics", "mechanics", "tl_tangent"]));
        assert!(!config.has(&["physics", "formulation"]));
        assert_eq!(config.text(&["physics", "mechanics"]), None);
    }

    #[test]
    fn a_text_that_can_be_read_in_two_ways_has_no_value() {
        for text in [
            "",
            "physics: {mechanics: {formulation: small_strain}",
            "physics: {mechanics: {formulation: small_strain}, mechanics: {formulation: b}}",
            "physics: {mechanics: {formulation: small_strain}}}",
            "physics: {mechanics: {formulation: 'a, formulation: b'}}",
            "physics: {mechanics: &a {formulation: small_strain}}",
            "physics: {<<: *base, mechanics: {formulation: small_strain}}",
            "physics: {mechanics:\n  {formulation: small_strain}\n",
            "physics:\n  mechanics:\n    formulation: a\n    formulation: b\n",
            "physics:\n  mechanics:\n    formulation: a\nphysics:\n  mechanics: {}\n",
            "physics:\n  mechanics:\n    <<: *base\n    formulation: a\n",
            "physics:\n  mechanics: &m\n    formulation: a\n",
            "physics:\n  mechanics:\n    formulation: *a\n",
            "physics:\n  mechanics:\n\tformulation: a\n",
            "a: 1\n---\nphysics:\n  mechanics:\n    formulation: a\n",
            "    x: 1\nphysics:\n  mechanics:\n    formulation: a\n",
        ] {
            assert_eq!(config(text).text(&PATH), None, "{text}");
        }
        assert_eq!(Config(None).text(&PATH), None);
    }

    #[test]
    fn a_mapping_in_braces_is_a_block() {
        let text = "mesh: {file: \"a.inp\", scale_factor: 1.0e-3}  # mm\nphysics:\n  mechanics: {enabled: true, \
                    formulation: small_strain}\n  damage: {}\nmaterials:\n  - {id: 0, regions: [0, 1], \
                    Elastic: {E: 210.0e9, nu: 0.3}}\n  - id: 1\n    Elastic: {E: 1}\n";
        let config = config(text);
        assert_eq!(config.text(&["mesh", "file"]), Some("a.inp"));
        assert_eq!(config.number(&["mesh", "scale_factor"]), Some(1e-3));
        assert_eq!(config.text(&PATH), Some("small_strain"));
        assert_eq!(config.text(&["physics", "damage"]), None);
        let items = config.items(&["materials"]).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].keys(&[]).unwrap(), ["id", "regions", "Elastic"]);
        assert_eq!(items[0].numbers(&["regions"]), Some(vec![0., 1.]));
        assert_eq!(items[0].number(&["Elastic", "nu"]), Some(0.3));
        assert_eq!(items[1].number(&["Elastic", "E"]), Some(1.));

        let text = "mesh: {file: a.inp,  # from the mesher\n  # in mm\n  scale_factor: 0.001}\nmaterials: [\n  \
                    {id: 0, regions: [0]},\n  {id: 1, regions: [1, 2]}]\nafter: 1\n";
        let config = Config::read(text);
        assert_eq!(config.number(&["mesh", "scale_factor"]), Some(1e-3));
        assert_eq!(config.text(&["after"]), Some("1"));
        let items = config.items(&["materials"]).unwrap();
        assert_eq!(items[1].numbers(&["regions"]), Some(vec![1., 2.]));
    }

    #[test]
    fn a_size_is_one_number_or_three() {
        let size = |text: &str| config(text).three(&["grid", "spacing"]);
        assert_eq!(size("grid:\n  spacing: 0.5\n"), Some([0.5; 3]));
        let all = Some([1., 2., 3.]);
        assert_eq!(size("grid:\n  spacing: [1, 2.0, 3e0]\n"), all);
        assert_eq!(
            size("grid:\n  spacing:\n  - 1\n  - 2\n  - 3\n  dims: 4\n"),
            all
        );
        assert_eq!(size("grid:\n  spacing:\n    - 1\n    - 2\n"), None);
        assert_eq!(size("grid:\n  spacing: [1, 2, x]\n"), None);
        assert_eq!(size("grid:\n  spacing:\n"), None);
    }

    #[test]
    fn a_list_of_blocks_has_an_item_for_each() {
        for gap in ["", "  "] {
            let text = "materials: # two\n- id: 0\n  regions: [1, 2]\n  Elastic:\n    E: 2.1e5 # MPa\n    \
                        nu: null\n- id: 1\n  regions:\n  - 3\n";
            let text = text.trim_end().replace('\n', &format!("\n{gap}"));
            let config = config(&text);
            let items = config.items(&["materials"]).unwrap();
            assert_eq!(items.len(), 2, "{text}");
            assert_eq!(items[0].keys(&[]).unwrap(), ["id", "regions", "Elastic"]);
            assert_eq!(items[0].keys(&["Elastic"]).unwrap(), ["E"]);
            assert_eq!(items[0].number(&["Elastic", "E"]), Some(2.1e5));
            assert_eq!(items[0].numbers(&["regions"]), Some(vec![1., 2.]));
            assert_eq!(items[1].keys(&[]).unwrap(), ["id", "regions"]);
            assert_eq!(items[1].numbers(&["regions"]), Some(vec![3.]));
        }
        for text in [
            "materials: []\n",
            "materials: &a\n- id: 0\n",
            "materials:\n  id: 0\n",
        ] {
            assert!(config(text).items(&["materials"]).is_none(), "{text}");
        }
        let odd = config("materials:\n- <<: *base\n  id: 0\n");
        assert_eq!(odd.items(&["materials"]).unwrap()[0].keys(&[]), None);
    }

    #[test]
    fn a_word_in_a_comment_does_not_count() {
        assert!(config("materials:\n- GTN:\n    q1: 1\n").mentions("gtn"));
        assert!(!config("# GTN\nGTN: null\nx: 1 # gtn\n").mentions("gtn"));
    }
}
