//! A table of results, one row for each step: what every analysis over time gives, with what one has
//! to know about its numbers.

use serde::{Deserialize, Serialize};

/// How far a result can be trusted, in one word, from the best to the worst. Of two numbers that are
/// put together the worse one counts. The notes give the reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// It follows from the numbers of the run, and nothing had to be assumed.
    Checked,
    /// Nodes without a load have no force left, in all steps.
    Balanced,
    /// It follows from the values of the step, and nothing looks for an error in these.
    Computed,
    /// Read from a file, so Studio cannot say how good it is.
    FromFile,
    /// Something was assumed or is missing.
    Estimate,
    /// The method itself still has to be compared with solutions that are known.
    Trial,
    /// Forces that nothing could be compared with.
    Unchecked,
    /// Nodes without a load have a force in some step, or stored energy does not fit the work or the
    /// strain, so the numbers can be wrong.
    NotBalanced,
}

impl Status {
    const ALL: [Self; 8] = [
        Self::Checked,
        Self::Balanced,
        Self::Computed,
        Self::FromFile,
        Self::Estimate,
        Self::Trial,
        Self::Unchecked,
        Self::NotBalanced,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Checked => "checked",
            Self::Balanced => "balanced",
            Self::Computed => "computed, not checked",
            Self::FromFile => "from a file",
            Self::Estimate => "estimate",
            Self::Trial => "trial",
            Self::Unchecked => "could not be checked",
            Self::NotBalanced => "not balanced",
        }
    }

    /// That of a saved table. It is a file now, which somebody may have changed, so it is not better
    /// than one.
    fn read(words: &str) -> Self {
        let known = Self::ALL.into_iter().find(|one| one.words() == words);
        known.map_or(Self::FromFile, |one| one.max(Self::FromFile))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    /// Empty for a number without a unit, `None` where nobody has named it.
    pub unit: Option<String>,
    /// It has numbers of nodes or elements, which are not drawn as a curve.
    #[serde(default)]
    pub is_place: bool,
    /// The rows with the least and the greatest value.
    #[serde(default)]
    pub ends: Option<[usize; 2]>,
    /// Where the columns of a table differ in it. Otherwise that of the table counts.
    #[serde(default)]
    pub status: Option<Status>,
    /// Among those that are drawn at first. In a table without any it is the first column.
    #[serde(default)]
    pub is_drawn: bool,
    /// Drawn as single dots and not as a line.
    #[serde(default)]
    pub is_dots: bool,
}

impl Column {
    pub fn new(name: impl Into<String>, unit: Option<String>) -> Self {
        Self {
            name: name.into(),
            unit,
            is_place: false,
            ends: None,
            status: None,
            is_drawn: false,
            is_dots: false,
        }
    }

    pub fn drawn(self, is_drawn: bool) -> Self {
        Self { is_drawn, ..self }
    }

    pub fn dots(self) -> Self {
        Self {
            is_dots: true,
            ..self
        }
    }

    pub fn with(self, status: Status) -> Self {
        Self {
            status: Some(status),
            ..self
        }
    }

    pub fn place(name: impl Into<String>) -> Self {
        Self {
            is_place: true,
            ..Self::new(name, Some(String::new()))
        }
    }

    fn title(&self) -> String {
        match self.unit.as_deref() {
            None | Some("") => self.name.clone(),
            Some(unit) => format!("{} ({unit})", self.name),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// `None` for a curve that does not come from a run.
    pub step: Option<u64>,
    pub time: Option<f64>,
    /// One for each column, `None` where there is no number.
    pub values: Vec<Option<f64>>,
}

/// A number that belongs to the whole table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Single {
    pub name: String,
    pub unit: String,
    /// `None` when there is none, which the checks explain.
    pub value: Option<f64>,
}

/// Something that must hold for the numbers of a table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Checked {
    /// Whose rule it is, and what its failure means.
    pub rule: String,
    pub holds: bool,
    /// What is asked for, and what there is.
    pub text: String,
}

/// The same number from Studio and from the solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compared {
    pub name: String,
    pub unit: Option<String>,
    /// The last step that both have, and the numbers there.
    pub step: u64,
    pub own: f64,
    pub solver: f64,
    /// The greatest difference in any step, as a part of the greatest number, and its step.
    pub part: Option<f64>,
    pub part_step: u64,
    /// Why they differ; empty when they are the same but for rounding.
    pub why: String,
    /// Both must be the same but for `why`. Otherwise they are different numbers, and how far they are apart is no
    /// difference between Studio and the solver.
    pub is_same: bool,
}

/// Sentences for the user, each said once.
#[derive(Debug, Default)]
pub struct Notes(pub Vec<String>);

impl Notes {
    pub fn add(&mut self, note: impl Into<String>) {
        let note = note.into();
        if !self.0.contains(&note) {
            self.0.push(note);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub title: String,
    pub status: Status,
    /// Assumptions, what was left out, and what is missing, each a sentence.
    pub notes: Vec<String>,
    /// Those of the notes that explain the status.
    #[serde(default)]
    pub reasons: Vec<String>,
    #[serde(default)]
    pub singles: Vec<Single>,
    #[serde(default)]
    pub checks: Vec<Checked>,
    /// Beside what the solver itself has written.
    #[serde(default)]
    pub compared: Vec<Compared>,
    /// The column along the horizontal axis; `None` for the time.
    #[serde(default)]
    pub across: Option<usize>,
    /// What the times are, with the unit where a file names one: "time" for those of a run.
    pub time_name: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

impl Series {
    pub fn new(title: impl Into<String>, columns: Vec<Column>) -> Self {
        Self {
            title: title.into(),
            status: Status::Checked,
            notes: Vec::new(),
            reasons: Vec::new(),
            singles: Vec::new(),
            checks: Vec::new(),
            compared: Vec::new(),
            across: None,
            time_name: "time".into(),
            columns,
            rows: Vec::new(),
        }
    }

    /// Something that one has to know.
    pub fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    /// Something that makes the numbers an estimate.
    pub fn doubt(&mut self, text: impl Into<String>) {
        self.status = self.status.max(Status::Estimate);
        self.explain(text);
    }

    /// Something that explains the status. It becomes a note where it is none yet.
    pub fn explain(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.notes.contains(&text) {
            self.notes.push(text.clone());
        }
        if !self.reasons.contains(&text) {
            self.reasons.push(text);
        }
    }

    pub fn add_notes(&mut self, notes: Notes) {
        for note in notes.0 {
            if !self.notes.contains(&note) {
                self.notes.push(note);
            }
        }
    }

    /// The reasons and notes of the tables from which some columns were taken.
    pub fn take_words(&mut self, from: &[(&Self, usize)]) {
        for (series, column) in from {
            // Other columns of the table can be worse, for reasons that do not matter here.
            if series.status_of(&series.columns[*column]) == series.status {
                series.reasons.iter().for_each(|why| self.explain(why));
            }
        }
        for note in from.iter().flat_map(|(series, _)| &series.notes) {
            if !self.notes.contains(note) {
                self.note(note.clone());
            }
        }
    }

    pub fn status_of(&self, column: &Column) -> Status {
        column.status.unwrap_or(self.status)
    }

    /// `values` has one number for each column. What is not finite counts as no number.
    pub fn row(&self, step: u64, time: Option<f64>, values: &[f64]) -> Row {
        // An empty sum is -0.0, which would be written so.
        let number = |n: usize| values.get(n).map(|x| x + 0.0).filter(|x| x.is_finite());
        Row {
            step: Some(step),
            time,
            values: (0..self.columns.len()).map(number).collect(),
        }
    }

    /// To be called when all rows are there. The table is as good as the worst of its columns.
    pub fn finish(mut self) -> Self {
        let statuses = self.columns.iter().filter_map(|column| column.status);
        self.status = statuses.fold(self.status, Status::max);
        for (n, column) in self.columns.iter_mut().enumerate() {
            let mut ends: Option<[(f64, usize); 2]> = None;
            for (row, value) in self.rows.iter().enumerate() {
                let Some(value) = value.values[n] else {
                    continue;
                };
                let [least, most] = ends.get_or_insert([(value, row); 2]);
                if value < least.0 {
                    *least = (value, row);
                }
                if value > most.0 {
                    *most = (value, row);
                }
            }
            column.ends = ends
                .filter(|_| !column.is_place)
                .map(|e| e.map(|(_, row)| row));
        }
        self
    }

    /// One column of `y` against one of `x`, row by row where the steps are the same, with the area
    /// below the curve up to each row.
    pub fn against(y: &Self, y_column: usize, x: &Self, x_column: usize) -> Result<Self, String> {
        let gone = "This curve is no longer there.";
        let along = x.columns.get(x_column).ok_or(gone)?;
        let up = y.columns.get(y_column).ok_or(gone)?;
        let unit = match (up.unit.as_deref(), along.unit.as_deref()) {
            (Some(unit), Some("")) | (Some(""), Some(unit)) => Some(unit.to_string()),
            (Some(a), Some(b)) => Some(format!("{a}·{b}")),
            _ => None,
        };
        let name = |series: &Self, column: &Column| format!("{} of {}", column.name, series.title);
        let columns = vec![
            Column {
                status: along.status,
                ..Column::new(name(x, along), along.unit.clone())
            },
            Column {
                status: up.status,
                ..Column::new(name(y, up), up.unit.clone())
            },
            Column::new("area below the curve", unit),
        ];
        let mut both = Self::new(format!("{} against {}", up.name, along.name), columns);
        both.across = Some(0);
        both.status = x.status_of(along).max(y.status_of(up));
        both.take_words(&[(x, x_column), (y, y_column)]);
        let mut before: Option<(f64, f64)> = None;
        let mut area = 0.0;
        for row in &y.rows {
            let same = |other: &&Row| other.step.is_some() && other.step == row.step;
            let value = x
                .rows
                .iter()
                .find(same)
                .and_then(|row| row.values[x_column]);
            let (Some(step), Some(value), Some(height)) = (row.step, value, row.values[y_column])
            else {
                continue;
            };
            if let Some((last, last_height)) = before {
                area += (value - last) * (height + last_height) / 2.0;
            }
            before = Some((value, height));
            both.rows
                .push(both.row(step, row.time, &[value, height, area]));
        }
        if both.rows.is_empty() {
            return Err("These two curves have no step in common.".into());
        }
        let left_out = y.rows.len() - both.rows.len();
        if left_out > 0 {
            both.doubt(format!(
                "{left_out} of {} steps have only one of the two numbers and are left out.",
                y.rows.len()
            ));
        }
        both.note(
            "The area begins with zero at the first of these steps, and goes straight from each \
             step to the next. For a force against the displacement along it, it is the work of \
             the force since then.",
        );
        Ok(both.finish())
    }

    /// A table for other programs. Lines that begin with `#` have the title, the status and the notes.
    pub fn csv(&self) -> String {
        let mut lines = vec![
            format!("# {}", one_line(&self.title)),
            format!("{STATUS}{}", self.status.words()),
        ];
        for column in &self.columns {
            if let Some(status) = column.status.filter(|own| *own != self.status) {
                let title = one_line(&column.title());
                lines.push(format!("{STATUS_OF}{title}: {}", status.words()));
            }
        }
        lines.extend(self.singles.iter().map(|one| {
            let value = one
                .value
                .map_or("none".into(), |x| format!("{x:?} {}", one.unit));
            format!("# {}: {}", one_line(&one.name), one_line(&value))
        }));
        lines.extend(self.checks.iter().map(|check| {
            let holds = if check.holds { "holds" } else { "fails" };
            format!(
                "# {holds}, {}: {}",
                one_line(&check.rule),
                one_line(&check.text)
            )
        }));
        lines.extend(self.compared.iter().map(|one| {
            let unit = one.unit.as_deref().unwrap_or_default();
            let part = one.part.map_or("not known".into(), |part| format!("{part:.1e}"));
            let apart = match one.is_same {
                true => "greatest difference",
                false => "not the same number, apart by up to",
            };
            let text = format!(
                "{}, step {}: Studio {:?} {unit}, solver {:?} {unit}; {apart} {part} of the greatest \
                 number, in step {}. {}",
                one.name, one.step, one.own, one.solver, one.part_step, one.why
            );
            format!("# beside the solver, {}", one_line(text.trim_end()))
        }));
        lines.extend(
            self.notes
                .iter()
                .map(|note| format!("# {}", one_line(note))),
        );
        for (n, column) in self.columns.iter().enumerate() {
            let Some(ends) = column.ends else {
                continue;
            };
            for (what, row) in ["least", "greatest"].into_iter().zip(ends) {
                let Some(row) = self.rows.get(row) else {
                    continue;
                };
                let when = |name: &str, x: Option<f64>| x.map(|x| format!(", {name} {x:?}"));
                let step = row.step.map(|step| format!(", step {step}"));
                lines.push(format!(
                    "# {what} of {}: {}{}{}",
                    one_line(&column.title()),
                    cell(row.values[n]),
                    step.unwrap_or_default(),
                    when(&one_line(&self.time_name), row.time).unwrap_or_default()
                ));
            }
        }
        let titles = self.columns.iter().map(|column| quoted(&column.title()));
        let head = ["step".to_string(), quoted(&self.time_name)]
            .into_iter()
            .chain(titles);
        lines.push(head.collect::<Vec<_>>().join(","));
        for row in &self.rows {
            let step = row.step.map(|step| step.to_string()).unwrap_or_default();
            let cells = [step, cell(row.time)];
            let values = row.values.iter().map(|value| cell(*value));
            lines.push(
                cells
                    .into_iter()
                    .chain(values)
                    .collect::<Vec<_>>()
                    .join(","),
            );
        }
        lines.push(String::new());
        lines.join("\n")
    }

    /// A curve that was measured or comes from another program, or a table that Studio has saved. The
    /// first line that is not a note has the names, or already numbers.
    pub fn from_csv(name: &str, text: &str) -> Result<Self, String> {
        let text = text.trim_start_matches('\u{feff}');
        let (notes, lines): (Vec<&str>, Vec<&str>) = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .partition(|line| line.starts_with('#'));
        let saved = notes.get(1).and_then(|line| line.strip_prefix(STATUS));
        let first = lines.first().ok_or("This file has no lines.")?;
        let between = separator(first, &lines)
            .ok_or("This file has only one column, or no commas between its numbers.")?;
        let mut table: Vec<Vec<String>> = lines.iter().map(|line| split(line, between)).collect();
        let sign = Sign::of(table.iter().flatten())?;
        let number = |text: &String| sign.number(text);
        let is_text = |row: &Vec<String>| row.iter().all(|text| number(text).is_none());
        let mut head = vec![String::new(); table[0].len()];
        if is_text(&table[0]) {
            head = table.remove(0);
        }
        // Some programs write the units in a line of their own.
        let has_units = table.first().is_some_and(|row| {
            is_text(row) && row.len() == head.len() && row.iter().any(|unit| !unit.is_empty())
        });
        let units = match has_units {
            true => table.remove(0),
            false => vec![String::new(); head.len()],
        };
        let is_too_long =
            |row: &&Vec<String>| row.iter().skip(head.len()).any(|text| !text.is_empty());
        if let Some(row) = table.iter().find(is_too_long) {
            return Err(format!(
                "A line of this file has {} columns and the first one {}: \"{}\". Names with \
                 spaces need quotes when only spaces are between the columns, and so do numbers \
                 with a comma when commas are.",
                row.len(),
                head.len(),
                start_of(&row.join(" "))
            ));
        }
        let names: Vec<(String, Option<String>)> = (head.iter().zip(&units).enumerate())
            .map(
                |(n, (text, unit))| match (text.is_empty(), unit.is_empty()) {
                    (true, true) => (format!("column {}", n + 1), None),
                    (true, false) => (format!("column {}", n + 1), Some(without_brackets(unit))),
                    (false, true) => name_and_unit(text),
                    (false, false) => (text.clone(), Some(without_brackets(unit))),
                },
            )
            .collect();
        let has_numbers = |n: usize| {
            table
                .iter()
                .any(|row| row.get(n).and_then(number).is_some())
        };
        let named = |what: &str| {
            names.iter().position(|(name, _)| {
                let mut words = name.split(|c: char| !c.is_alphabetic());
                words.next().unwrap_or_default().eq_ignore_ascii_case(what)
            })
        };
        let time_column = named("time");
        let time = time_column.filter(|n| has_numbers(*n));
        // The steps of another run mean nothing here, unless there is nothing else to go along.
        let step = named("step").filter(|n| time.is_some() || !has_numbers(*n));
        let kept: Vec<usize> = (0..names.len())
            .filter(|n| Some(*n) != time_column && Some(*n) != step)
            .collect();
        let of_place = [" with the least", " with the greatest"];
        let columns = kept.iter().map(|n| {
            let (name, unit) = &names[*n];
            match saved.is_some() && of_place.iter().any(|end| name.ends_with(end)) {
                true => Column::place(name.clone()),
                false => Column::new(name.clone(), unit.clone()),
            }
        });
        let mut series = Self::new(name, columns.collect());
        series.status = Status::FromFile;
        series.across = if time.is_none() { Some(0) } else { None };
        if let Some((name, unit)) = time.map(|n| &names[n]) {
            let name = match name.eq_ignore_ascii_case("time") {
                true => "time",
                false => name,
            };
            series.time_name = match unit {
                Some(unit) => format!("{name} ({unit})"),
                None => name.into(),
            };
        }
        let (mut empty, mut unread) = (Vec::new(), 0);
        for row in &table {
            if is_text(row) {
                empty.push(row.join(" "));
                continue;
            }
            let is_word = |text: &&String| !text.is_empty() && number(text).is_none();
            unread += row.iter().filter(is_word).count();
            let at = |n: usize| row.get(n).and_then(number);
            series.rows.push(Row {
                step: None,
                time: time.and_then(at),
                values: kept.iter().map(|n| at(*n)).collect(),
            });
        }
        let least = if time.is_none() { 2 } else { 1 };
        if kept.len() < least || !kept.iter().any(|n| has_numbers(*n)) {
            return Err(
                "There is no curve in this file. It needs a column of times or another \
                        quantity, and beside it at least one of numbers."
                    .into(),
            );
        }
        if let Some(status) = saved {
            series.title = format!("{} ({name})", notes[0].trim_start_matches(['#', ' ']));
            series.status = Status::read(status);
            let ends = ["# least of ", "# greatest of "];
            for line in &notes[2..] {
                if let Some((title, status)) =
                    (line.strip_prefix(STATUS_OF)).and_then(|line| line.rsplit_once(": "))
                {
                    let is_it = |column: &&mut Column| one_line(&column.title()) == title;
                    if let Some(column) = series.columns.iter_mut().find(is_it) {
                        column.status = Some(Status::read(status));
                    }
                } else if !ends.iter().any(|end| line.starts_with(end)) {
                    series.note(line.trim_start_matches(['#', ' ']));
                }
            }
        }
        let mut more = vec![format!(
            "Read from a file: {} between the columns, and {}.",
            match between {
                ' ' => "spaces",
                '\t' => "tabs",
                ';' => "semicolons",
                _ => "commas",
            },
            match sign {
                Sign::Point => "a point as decimal sign",
                Sign::Comma => "a comma as decimal sign",
                Sign::Groups => "commas between the thousands",
            }
        )];
        if series.time_name != "time" {
            more.push(format!(
                "The file names its times \"{}\". A run names no unit of time, so compare with care.",
                series.time_name
            ));
        }
        if !empty.is_empty() {
            more.push(format!(
                "Lines without a number are left out: {}, the first \"{}\".",
                empty.len(),
                start_of(&empty[0])
            ));
        }
        if unread > 0 {
            more.push(format!(
                "Cells that are not a number are left empty: {unread}."
            ));
        }
        for note in more {
            if !series.notes.contains(&note) {
                series.note(note);
            }
        }
        Ok(series.finish())
    }
}

/// Begins the second line of a table that Studio has saved.
const STATUS: &str = "# status: ";
/// The same for one column, before its title.
const STATUS_OF: &str = "# status of ";

/// What a comma within a cell is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sign {
    /// There is none.
    Point,
    Comma,
    /// As in 1,234.5.
    Groups,
}

impl Sign {
    /// One answer for the whole file, because 1,234 can be read in two ways.
    fn of<'a>(cells: impl Iterator<Item = &'a String>) -> Result<Self, String> {
        let is_number = |text: &&String| {
            let text = text.replace(',', ".");
            let mut signs = text.chars();
            signs.any(|c| c.is_ascii_digit())
                && text
                    .chars()
                    .all(|c| c.is_ascii_digit() || "+-.eE".contains(c))
        };
        let numbers: Vec<&String> = cells.filter(is_number).collect();
        let has_comma = |text: &&&String| text.contains(',');
        if !numbers.iter().any(|text| text.contains(',')) {
            return Ok(Self::Point);
        }
        let is_grouped = numbers
            .iter()
            .filter(has_comma)
            .all(|text| is_grouped(text));
        // A date such as 1.2.2026 says nothing about it.
        let is_one = |text: &str| text.replace(',', "").parse::<f64>().is_ok();
        let has_point = (numbers.iter()).any(|text| text.contains('.') && is_one(text));
        match (is_grouped, has_point) {
            (true, true) => Ok(Self::Groups),
            (false, false) => Ok(Self::Comma),
            (true, false) => Err(
                "The commas in the numbers of this file can stand before decimals or between \
                 thousands. Save it with a point as decimal sign."
                    .into(),
            ),
            (false, true) => Err(
                "The numbers of this file have both points and commas, so it is not clear which is \
                 the decimal sign. Save it with points only."
                    .into(),
            ),
        }
    }

    fn number(self, text: &str) -> Option<f64> {
        let text = match self {
            Self::Point => text.into(),
            Self::Comma => text.replace(',', "."),
            Self::Groups => text.replace(',', ""),
        };
        text.parse().ok().filter(|x: &f64| x.is_finite())
    }
}

/// With a comma before each three digits, as in 1,234 or -12,345.6, but not 0,125.
fn is_grouped(text: &str) -> bool {
    let text = text.trim_start_matches(['+', '-']);
    let whole = text.split('.').next().unwrap_or_default();
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    let is_digits = |text: &str| text.chars().all(|c| c.is_ascii_digit());
    let mut has_more = false;
    (1..=3).contains(&first.len())
        && is_digits(first)
        && !first.starts_with('0')
        && groups.all(|group| {
            has_more = true;
            group.len() == 3 && is_digits(group)
        })
        && has_more
}

/// The sign between the columns; a space for any run of white space.
fn separator(first: &str, lines: &[&str]) -> Option<char> {
    let signs = [';', '\t', ',', ' '];
    let found = signs
        .into_iter()
        .find(|sign| split(first, *sign).len() > 1)?;
    // With decimal commas and spaces between the columns, the commas would cut the numbers: "0,5 1,2".
    let has_two = |cell: &String| {
        let parts: Vec<&str> = cell.split_whitespace().collect();
        parts.len() > 1 && parts.iter().all(|part| part.parse::<f64>().is_ok())
    };
    let is_cut = |line: &&str| split(line, ',').iter().any(has_two);
    match found == ',' && lines.iter().any(is_cut) {
        true => Some(' '),
        false => Some(found),
    }
}

/// "force (N)" or "force [N]" as the name and the unit.
fn name_and_unit(title: &str) -> (String, Option<String>) {
    let ends = [(" (", ')'), (" [", ']')];
    let found = ends.into_iter().find_map(|(open, close)| {
        let (name, unit) = title.strip_suffix(close)?.rsplit_once(open)?;
        (!name.trim().is_empty() && !unit.is_empty()).then(|| (name.trim(), unit))
    });
    match found {
        Some((name, unit)) => (name.into(), Some(unit.into())),
        None => (title.into(), None),
    }
}

fn without_brackets(unit: &str) -> String {
    let inner = |open, close| unit.strip_prefix(open)?.strip_suffix(close);
    let inner = inner('(', ')').or_else(|| inner('[', ']'));
    inner.unwrap_or(unit).into()
}

fn start_of(text: &str) -> String {
    text.chars().take(60).collect()
}

fn one_line(text: &str) -> String {
    text.split(char::is_control).collect::<Vec<_>>().join(" ")
}

fn cell(value: Option<f64>) -> String {
    value.map(|x| format!("{x:?}")).unwrap_or_default()
}

fn quoted(text: &str) -> String {
    let text = one_line(text);
    match text.contains([',', '"', ';']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text,
    }
}

/// The cells of a line. A sign within quotes does not end a cell. Several spaces count as one.
pub(super) fn split(line: &str, between: char) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut is_quoted = false;
    let line = if between == ' ' { line.trim() } else { line };
    let mut signs = line.chars().peekable();
    while let Some(sign) = signs.next() {
        let is_end = sign == between || (between == ' ' && sign.is_whitespace());
        let last = cells.last_mut().expect("there is always one");
        match sign {
            '"' if is_quoted && signs.peek() == Some(&'"') => {
                last.push('"');
                signs.next();
            }
            '"' => is_quoted = !is_quoted,
            _ if is_end && !is_quoted => {
                if between != ' ' || !last.is_empty() {
                    cells.push(String::new());
                }
            }
            _ => last.push(sign),
        }
    }
    cells.iter().map(|cell| cell.trim().to_string()).collect()
}
