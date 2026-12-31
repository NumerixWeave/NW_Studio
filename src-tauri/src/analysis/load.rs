//! A body and its fields, read from a run.
//!
//! All nodes are kept in memory, 24 bytes for each vector. Elements can be many times larger, so a sum
//! goes through them in blocks and forgets each block after its use.

use std::collections::BTreeSet;

use super::body::{Body, Group, Vector};
use super::job::Stop;
use super::selection::Kind;
use super::values::alive;
use crate::elements::{Element, Rule};
use crate::view::index::{Array, Cells, Field, Mesh, Results};

/// Elements that are read together: 85 MB of numbers for a stress at 27 points.
const BLOCK: usize = 1 << 16;

/// A file has other numbers than at the beginning.
pub const CHANGED: &str = "The files of this run have changed during the work. Start it again.";

pub struct Loader<'a> {
    results: &'a Results,
    pub mesh: &'a Mesh,
    /// Closing the results ends the work too.
    is_stopped: Stop<'a>,
    block: usize,
}

/// What belongs to the elements of a group, element by element.
pub struct Rows {
    /// Numbers of the regions; 0 where the run names none.
    pub regions: Vec<i64>,
    /// The numbers of each field that was asked for.
    pub fields: Vec<Vec<f64>>,
}

/// The integration points of the elements of an entry of the mesh, or why there are none.
pub type RuleOf<'a> = &'a dyn Fn(&Cells) -> Result<Rule, String>;

impl<'a> Loader<'a> {
    pub fn new(results: &'a Results, mesh: &'a Mesh, is_stopped: Stop<'a>) -> Self {
        Self {
            results,
            mesh,
            is_stopped,
            block: BLOCK,
        }
    }

    pub fn go_on(&self) -> Result<(), String> {
        match (self.is_stopped)() {
            true => Err("Stopped.".into()),
            false => self.results.go_on(),
        }
    }

    /// Three numbers for each node, as places or displacements.
    pub fn vectors(&self, array: &Array) -> Result<Vec<Vector>, String> {
        self.nodes(array, |row: &[f64]| [row[0], row[1], row[2]], 3)
    }

    pub fn numbers(&self, array: &Array) -> Result<Vec<f64>, String> {
        self.nodes(array, |row: &[f64]| row[0], 1)
    }

    fn nodes<T>(
        &self,
        array: &Array,
        of_row: impl Fn(&[f64]) -> T,
        width: usize,
    ) -> Result<Vec<T>, String> {
        self.results.check(array)?;
        let mut all = Vec::with_capacity(array.shape[0]);
        self.results.for_each_piece(array, width, |numbers| {
            self.go_on()?;
            all.extend(numbers.chunks_exact(width).map(&of_row));
            Ok(())
        })?;
        Ok(all)
    }

    /// The regions of the elements; only 0 where the run names none.
    pub fn regions(&self, elements: Option<&[u32]>) -> Result<BTreeSet<i64>, String> {
        let Some(array) = &self.mesh.element_region else {
            return Ok(BTreeSet::from([0]));
        };
        let mut all = BTreeSet::new();
        let mut add = |rows: &[f64]| all.extend(rows.iter().map(|region| *region as i64));
        match elements {
            Some(elements) => add(&self.results.rows(array, 1, elements)?),
            None => self.results.for_each_piece(array, 1, |rows| {
                add(rows);
                self.go_on()
            })?,
        }
        Ok(all)
    }

    /// That of each element, where the run names them.
    pub fn region_of_each(&self) -> Result<Option<Vec<i64>>, String> {
        let Some(array) = &self.mesh.element_region else {
            return Ok(None);
        };
        let mut all = Vec::with_capacity(self.mesh.element_count());
        self.results.for_each_piece(array, 1, |rows| {
            all.extend(rows.iter().map(|region| *region as i64));
            self.go_on()
        })?;
        Ok(Some(all))
    }

    /// Hand over the elements in blocks: a body that has only them, and what belongs to them. `body`
    /// comes with its places. `elements` rise. Those that are eroded in the step `eroded_in` are left
    /// out, and counted in the answer.
    pub fn for_each_block(
        &self,
        body: &mut Body,
        elements: Option<&[u32]>,
        eroded_in: Option<u64>,
        fields: &[&Field],
        rule_of: RuleOf,
        mut take: impl FnMut(&Body, &Rows) -> Result<(), String>,
    ) -> Result<usize, String> {
        let alive = match eroded_in {
            Some(step) => alive(self.results, step, Kind::Elements)?,
            None => None,
        };
        let is_alive = |number: &u32| alive.as_ref().is_none_or(|all| all[*number as usize]);
        let (mut end, mut eroded) = (0, 0);
        for cells in &self.mesh.cells {
            let first = end;
            end += cells.nodes.shape[0];
            // Of the chosen elements, those of this entry of the mesh.
            let own = elements.map(|all| {
                let from = all.partition_point(|number| (*number as usize) < first);
                let to = all.partition_point(|number| (*number as usize) < end);
                &all[from..to]
            });
            let count = own.map_or(end - first, <[u32]>::len);
            for start in (0..count).step_by(self.block) {
                self.go_on()?;
                let part = start..count.min(start + self.block);
                let mut numbers: Vec<u32> = match own {
                    Some(own) => own[part].to_vec(),
                    None => part.map(|n| (first + n) as u32).collect(),
                };
                let asked = numbers.len();
                numbers.retain(is_alive);
                eroded += asked - numbers.len();
                if numbers.is_empty() {
                    continue;
                }
                let (group, rows) = self.read(cells, first, numbers, fields, rule_of(cells)?)?;
                body.groups = vec![group];
                take(body, &rows)?;
            }
        }
        body.groups.clear();
        Ok(eroded)
    }

    fn read(
        &self,
        cells: &Cells,
        first: usize,
        numbers: Vec<u32>,
        fields: &[&Field],
        rule: Rule,
    ) -> Result<(Group, Rows), String> {
        let element = Element::of(cells.vtk_type).ok_or("This element is not known.")?;
        let within: Vec<u32> = numbers.iter().map(|n| n - first as u32).collect();
        let nodes = self
            .results
            .rows(&cells.nodes, element.nodes.len(), &within)?;
        let count = self.mesh.node_count() as f64;
        if nodes.iter().any(|node| !(0.0..count).contains(node)) {
            return Err("An element has a node that the mesh does not have.".into());
        }
        let regions = match &self.mesh.element_region {
            Some(array) => {
                let rows = self.results.rows(array, 1, &numbers)?;
                rows.into_iter().map(|region| region as i64).collect()
            }
            None => vec![0; numbers.len()],
        };
        let of_field = |field: &&Field| {
            let row = field.values.shape[1..].iter().product();
            self.results.rows(&field.values, row, &numbers)
        };
        let fields = fields.iter().map(of_field).collect::<Result<_, _>>()?;
        let group = Group {
            element,
            rule,
            numbers,
            nodes: nodes.into_iter().map(|node| node as u32).collect(),
        };
        Ok((group, Rows { regions, fields }))
    }

    /// The chosen elements in memory at once, group by group. For a part of a large run.
    pub fn body(
        &self,
        elements: Option<&[u32]>,
        eroded_in: Option<u64>,
        fields: &[&Field],
        rule_of: RuleOf,
    ) -> Result<(Body, Rows), String> {
        let mut body = Body {
            places: self.vectors(&self.mesh.points)?,
            groups: Vec::new(),
        };
        let mut groups: Vec<Group> = Vec::new();
        let mut all = Rows {
            regions: Vec::new(),
            fields: vec![Vec::new(); fields.len()],
        };
        self.for_each_block(
            &mut body,
            elements,
            eroded_in,
            fields,
            rule_of,
            |block, rows| {
                let new = &block.groups[0];
                match groups.last_mut() {
                    Some(last) if last.element == new.element && last.rule == new.rule => {
                        last.numbers.extend(&new.numbers);
                        last.nodes.extend(&new.nodes);
                    }
                    _ => groups.push(Group {
                        element: new.element,
                        rule: new.rule.clone(),
                        numbers: new.numbers.clone(),
                        nodes: new.nodes.clone(),
                    }),
                }
                all.regions.extend(&rows.regions);
                for (all, new) in all.fields.iter_mut().zip(&rows.fields) {
                    all.extend(new);
                }
                Ok(())
            },
        )?;
        body.groups = groups;
        Ok((body, all))
    }

    #[cfg(test)]
    pub fn in_blocks_of(mut self, block: usize) -> Self {
        self.block = block;
        self
    }
}
