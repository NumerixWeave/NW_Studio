//! One number for each place of a field, and that number where the window needs it.

use rayon::prelude::*;

use super::index::{Array, At, Field, Mesh, Results, Shape, MAX_LAYER};
use super::surface::{Surface, NONE};
use super::tensor::{invariants, mises, Invariant, Places};

/// How several numbers at one place become one.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reduce {
    /// The number at this place of the components.
    Component(usize),
    /// Length of a vector.
    Length,
    /// Equivalent stress after von Mises. Of the mean stress of an element, when the field has
    /// values at integration points.
    Mises,
    /// Of the mean stress or strain too.
    Invariant(Invariant),
}

/// Which number an element shows of those at its integration points.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Over {
    /// That of the mean of the components.
    #[default]
    Mean,
    Largest,
    Smallest,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Reducer {
    Component(usize),
    Length,
    Mises(Places),
    Invariant(Invariant, Places),
}

impl Reducer {
    pub(crate) fn new(reduce: Reduce, field: &Field) -> Result<Self, String> {
        let width = field.width();
        let not_so =
            |what: &str| format!("This field has {width} numbers at a place and no {what}.");
        match reduce {
            Reduce::Component(place) if place < width => Ok(Self::Component(place)),
            Reduce::Component(place) => Err(not_so(&format!("number {place}"))),
            Reduce::Length if width == 2 || width == 3 => Ok(Self::Length),
            Reduce::Length => Err(not_so("length")),
            Reduce::Mises => (Places::of(field).filter(|_| is_stress(field)))
                .map(Self::Mises)
                .ok_or_else(|| not_so("equivalent stress")),
            Reduce::Invariant(which) => (Places::of(field))
                .filter(|_| invariants(field).contains(&which))
                .map(|places| Self::Invariant(which, places))
                .ok_or_else(|| not_so("such invariant")),
        }
    }

    /// The components that count, and the same reduction for a row that has only these.
    pub(crate) fn narrow(self, width: usize) -> (Vec<usize>, Self) {
        match self {
            Self::Component(place) => (vec![place], Self::Component(0)),
            Self::Length => ((0..width).collect(), self),
            Self::Mises(places) => {
                let (columns, places) = places.narrow();
                (columns, Self::Mises(places))
            }
            Self::Invariant(which, places) => {
                let (columns, places) = places.narrow();
                (columns, Self::Invariant(which, places))
            }
        }
    }

    pub(crate) fn of(self, row: &[f64]) -> f64 {
        match self {
            Self::Component(place) => row[place],
            Self::Length => row.iter().map(|x| x * x).sum::<f64>().sqrt(),
            Self::Mises(places) => mises(places.six(row)),
            Self::Invariant(which, places) => which.of(places.six(row)),
        }
    }

    /// The least and the greatest number at the points of an element, without points that have no
    /// volume. Not a number, when there is none.
    fn at_points(self, element: &[f64], weights: Option<&[f64]>, points: usize) -> [f64; 2] {
        let rows = element.chunks_exact(element.len() / points).enumerate();
        rows.filter(|(point, _)| weights.is_none_or(|weights| weights[*point] > 0.0))
            .map(|(_, row)| self.of(row))
            .fold([f64::NAN; 2], |[least, most], x| {
                [least.min(x), most.max(x)]
            })
    }
}

fn is_stress(field: &Field) -> bool {
    field.quantity.as_deref() == Some("stress")
}

/// The reductions that make sense for a field.
pub fn choices(field: &Field) -> Vec<Reduce> {
    let width = field.width();
    let mut all = Vec::new();
    let invariants = invariants(field);
    if !invariants.is_empty() {
        all.extend(is_stress(field).then_some(Reduce::Mises));
        all.extend(invariants.into_iter().map(Reduce::Invariant));
    } else if width == 2 || width == 3 {
        all.push(Reduce::Length);
    }
    all.extend((0..width).map(Reduce::Component));
    all
}

/// How the integration points of an element became one value.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mean {
    /// There was one value from the start.
    None,
    Plain,
    /// By the volume of each point.
    Weighted,
    /// By the volume where it is known, and plain in the other elements.
    Mixed,
}

/// One number for each node or each element. The picture needs 32 bits, an analysis takes 64.
#[derive(Debug, PartialEq)]
pub struct Values<T = f32> {
    pub is_at_nodes: bool,
    pub mean: Mean,
    pub numbers: Vec<T>,
}

/// The numbers at one place, as they are in the file.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Probe {
    /// The number that the picture shows there.
    pub value: f64,
    /// All components; means over the integration points of an element.
    pub components: Vec<f64>,
    /// Integration points behind the means, else 1.
    pub points: usize,
    pub mean: Mean,
    /// The least and the greatest number at the integration points behind the means.
    pub at_points: Option<[f64; 2]>,
    /// The run has taken this place out by this step.
    pub is_eroded: bool,
}

impl Probe {
    pub(crate) fn shown(&self, over: Over) -> f64 {
        match (over, self.at_points) {
            (Over::Largest, Some([_, most])) => most,
            (Over::Smallest, Some([least, _])) => least,
            _ => self.value,
        }
    }
}

impl Results {
    pub(crate) fn field(&self, step: u64, name: &str) -> Result<&Field, String> {
        self.steps
            .iter()
            .find(|known| known.step == step)
            .and_then(|step| step.fields.get(name))
            .ok_or_else(|| format!("Step {step} of this run has no field {name:?}."))
    }

    pub fn is_at_nodes(&self, step: u64, name: &str) -> Result<bool, String> {
        Ok(self.field(step, name)?.at == At::Node)
    }

    /// How the values at the integration points of an element become one.
    pub(crate) fn mean_of(&self, field: &Field) -> Result<Mean, String> {
        let points = match field.at {
            At::Point => field.values.shape[1],
            _ => 1,
        };
        Ok(match self.shares(field)?.map(|shares| shares.unknown) {
            Some(unknown) if unknown == field.values.shape[0] => Mean::Plain,
            Some(1..) => Mean::Mixed,
            Some(0) => Mean::Weighted,
            None => kind_of(points, self.volumes(field).is_some()),
        })
    }

    /// The volumes of the integration points of a field, where the run has them.
    pub(crate) fn volumes(&self, field: &Field) -> Option<&Array> {
        let Shape::Mesh(mesh) = &self.shape else {
            return None;
        };
        let volumes = mesh.point_volumes.as_ref()?;
        (field.at == At::Point && field.values.shape[..2] == volumes.shape[..]).then_some(volumes)
    }

    /// The field that names the eroded elements of a step, and its values for each element.
    pub(crate) fn erosion(&self, step: u64) -> Result<Option<(&Field, usize)>, String> {
        let known = self.steps.iter().find(|known| known.step == step);
        let is_erosion = |field: &&Field| field.quantity.as_deref() == Some("eroded");
        let Some(field) = known.and_then(|step| step.fields.values().find(is_erosion)) else {
            return Ok(None);
        };
        let points = match field.at {
            At::Element => 1,
            At::Point => field.values.shape[1],
            At::Node | At::Cell => 0,
        };
        if points == 0 || field.width() != 1 || !field.values.dtype.is_whole() {
            return Err("This run does not say in a usable way which elements are eroded.".into());
        }
        Ok(Some((field, points)))
    }

    /// The array that says what is eroded in a step.
    pub(crate) fn erosion_array(&self, step: u64) -> Option<&Array> {
        let erosion = self.erosion(step).ok().flatten();
        erosion.map(|(field, _)| &field.values)
    }

    pub fn is_eroded(&self, step: u64, element: usize) -> Result<bool, String> {
        let mut is_eroded = false;
        if let Some((field, points)) = self.erosion(step)? {
            let first = std::iter::once(element * points);
            self.read_part(&field.values, first, points, |own| {
                is_eroded = !own.contains(&0.0);
            })?;
        }
        Ok(is_eroded)
    }

    /// Whether each element is still there in a step; `None` where the run does not say so.
    pub fn alive(&self, step: u64) -> Result<Option<Vec<bool>>, String> {
        let Some((field, points)) = self.erosion(step)? else {
            return Ok(None);
        };
        self.check(&field.values)?;
        let mut alive = Vec::with_capacity(field.values.shape[0]);
        self.for_each_piece(&field.values, points, |rows| {
            // An element is gone with its last point.
            alive.par_extend(rows.par_chunks_exact(points).map(|own| own.contains(&0.0)));
            Ok(())
        })?;
        Ok(Some(alive))
    }

    pub fn points(&self, mesh: &Mesh) -> Result<Vec<[f32; 3]>, String> {
        self.check(&mesh.points)?;
        let mut points = Vec::with_capacity(mesh.node_count());
        self.for_each_piece(&mesh.points, 3, |numbers| {
            points.extend(
                numbers
                    .chunks_exact(3)
                    .map(|p| [p[0], p[1], p[2]].map(|x| x as f32)),
            );
            Ok(())
        })?;
        Ok(points)
    }

    /// A field on a mesh.
    pub fn values(&self, step: u64, name: &str, reduce: Reduce) -> Result<Values, String> {
        self.values_and(step, name, reduce, Over::Mean, |_| ())
    }

    /// The same with all digits of the file.
    pub(crate) fn exact_values(
        &self,
        step: u64,
        name: &str,
        how: (Reduce, Over),
    ) -> Result<Vec<f64>, String> {
        let values = self.values_as(step, name, how, |x| x, |_| ())?;
        Ok(values.numbers)
    }

    /// `also` gets the same rows of the file, whole elements at a time, so that nobody has to read
    /// it again.
    pub(crate) fn values_and(
        &self,
        step: u64,
        name: &str,
        reduce: Reduce,
        over: Over,
        also: impl FnMut(&[f64]),
    ) -> Result<Values, String> {
        self.values_as(step, name, (reduce, over), |x| x as f32, also)
    }

    fn values_as<T: Send>(
        &self,
        step: u64,
        name: &str,
        (reduce, over): (Reduce, Over),
        number: impl Fn(f64) -> T + Sync,
        mut also: impl FnMut(&[f64]),
    ) -> Result<Values<T>, String> {
        let field = self.field(step, name)?;
        if field.at == At::Cell {
            return Err("This field belongs to a grid.".into());
        }
        let rule = Reducer::new(reduce, field)?;
        let width = field.width();
        let points = match field.at {
            At::Point => field.values.shape[1],
            _ => 1,
        };
        self.check(&field.values)?;
        let volumes = self.volumes(field);
        let mut volume_reader = volumes.map(|array| self.reader(array)).transpose()?;
        let shares = self.shares(field)?;
        let mut left = (shares.as_ref()).and_then(|shares| shares.of_points.as_deref());
        let mut numbers = Vec::with_capacity(field.values.shape[0]);
        let mut known: Vec<f64> = Vec::new();
        self.for_each_piece(&field.values, width * points, |rows| {
            let own: &[f64] = match &mut volume_reader {
                Some(reader) => {
                    let own = reader.next(rows.len() / width)?;
                    check_volumes(own, points)?;
                    own
                }
                None => {
                    known.clear();
                    if let Some(shares) = &mut left {
                        let (own, rest) = shares.split_at(rows.len() / width);
                        known.par_extend(own.par_iter().map(|share| f64::from(*share)));
                        *shares = rest;
                    }
                    &known
                }
            };
            let elements = rows.par_chunks_exact(width * points).with_min_len(4096);
            numbers.par_extend(elements.enumerate().map_init(
                || vec![0.0; width],
                |mean, (place, element)| {
                    if points == 1 {
                        return number(rule.of(element));
                    }
                    let own = own.get(place * points..(place + 1) * points);
                    number(match over {
                        Over::Mean => {
                            mean_of(element, own, points, mean);
                            rule.of(mean)
                        }
                        Over::Largest => rule.at_points(element, own, points)[1],
                        Over::Smallest => rule.at_points(element, own, points)[0],
                    })
                },
            ));
            also(rows);
            Ok(())
        })?;
        Ok(Values {
            is_at_nodes: field.at == At::Node,
            mean: self.mean_of(field)?,
            numbers,
        })
    }

    /// The field at a node or an element, or at a cell of a grid, by its three numbers.
    pub fn probe(
        &self,
        step: u64,
        name: &str,
        reduce: Reduce,
        place: &[usize],
    ) -> Result<Probe, String> {
        let field = self.field(step, name)?;
        let rule = Reducer::new(reduce, field)?;
        let sizes = &field.values.shape;
        let places = if field.at == At::Cell { 3 } else { 1 };
        if place.len() != places || place.iter().zip(sizes).any(|(at, size)| at >= size) {
            return Err("There is no such place in this field.".into());
        }
        let row = place
            .iter()
            .zip(sizes)
            .fold(0, |row, (at, size)| row * size + at);
        let points = if field.at == At::Point { sizes[1] } else { 1 };
        let width = field.width();
        let mut own = Vec::new();
        let volumes = self.volumes(field);
        if let Some(volumes) = volumes {
            self.read_part(volumes, std::iter::once(row * points), points, |part| {
                own.extend_from_slice(part);
            })?;
            check_volumes(&own, points)?;
        } else if let Some(shares) = self.shares_of(field, row)? {
            own = shares;
        }
        let mut components = vec![0.0; width];
        let length = width * points;
        let mut at_points = None;
        self.read_part(
            &field.values,
            std::iter::once(row * length),
            length,
            |part| {
                let own = own.get(..points);
                mean_of(part, own, points, &mut components);
                at_points = (points > 1).then(|| rule.at_points(part, own, points));
            },
        )?;
        Ok(Probe {
            value: rule.of(&components),
            components,
            points,
            mean: kind_of(points, !own.is_empty()),
            at_points,
            is_eroded: false,
        })
    }

    /// The cells of a grid with the number `place` along `axis`. The first of the two other axes
    /// runs fastest. Only this layer is read, not the field.
    pub fn slice(
        &self,
        step: u64,
        name: &str,
        reduce: Reduce,
        axis: usize,
        place: usize,
    ) -> Result<Vec<f32>, String> {
        let numbers = self.exact_slice(step, name, reduce, axis, place)?;
        Ok(numbers.into_iter().map(|x| x as f32).collect())
    }

    /// The same with all digits of the file.
    pub(crate) fn exact_slice(
        &self,
        step: u64,
        name: &str,
        reduce: Reduce,
        axis: usize,
        place: usize,
    ) -> Result<Vec<f64>, String> {
        let Shape::Grid(grid) = &self.shape else {
            return Err("This run has a mesh, not a grid.".into());
        };
        let field = self.field(step, name)?;
        let rule = Reducer::new(reduce, field)?;
        let width = field.width();
        let [nx, ny, nz] = grid.shape;
        let (columns, rows) = grid.layer(axis, place)?;
        if columns.saturating_mul(rows) > MAX_LAYER {
            return Err("One layer of this grid is too large to show.".into());
        }
        self.check(&field.values)?;
        // z runs fastest in the file. One read for each line along z, or for each layer across x.
        let first = |x: usize, y: usize, z: usize| ((x * ny + y) * nz + z) * width;
        let (starts, length): (Vec<usize>, usize) = match axis {
            0 => (vec![first(place, 0, 0)], ny * nz * width),
            1 => ((0..nx).map(|x| first(x, place, 0)).collect(), nz * width),
            _ => ((0..nx).map(|x| first(x, 0, 0)).collect(), ny * nz * width),
        };
        let mut numbers = vec![0.0; columns * rows];
        let mut x = 0;
        self.read_part(&field.values, starts.into_iter(), length, |part| {
            for (at, cell) in part.chunks_exact(width).enumerate() {
                let (y, z) = (at / nz, at % nz);
                let target = match axis {
                    0 => y + columns * z,
                    1 => x + columns * z,
                    _ if z == place => x + columns * y,
                    _ => continue,
                };
                numbers[target] = rule.of(cell);
            }
            x += 1;
        })?;
        Ok(numbers)
    }
}

fn kind_of(points: usize, is_weighted: bool) -> Mean {
    match (points, is_weighted) {
        (1, _) => Mean::None,
        (_, false) => Mean::Plain,
        (_, true) => Mean::Weighted,
    }
}

/// A volume may be zero, as long as the element has one. Anything else would give a wrong mean.
fn check_volumes(volumes: &[f64], points: usize) -> Result<(), String> {
    let is_good = |element: &[f64]| {
        let whole = element.iter().sum::<f64>();
        element.iter().all(|x| *x >= 0.0) && whole > 0.0 && whole.is_finite()
    };
    match volumes.par_chunks(points).all(is_good) {
        true => Ok(()),
        false => Err("The volumes of the integration points of this run are damaged.".into()),
    }
}

/// The mean of the rows of an element; plain without weights.
fn mean_of(element: &[f64], weights: Option<&[f64]>, points: usize, mean: &mut [f64]) {
    let whole = weights.map_or(points as f64, |weights| weights.iter().sum());
    mean.fill(0.0);
    for (number, point) in element.chunks_exact(mean.len()).enumerate() {
        let share = weights.map_or(1.0, |weights| weights[number]) / whole;
        // A point without a volume has no say, also when it has no number.
        if share > 0.0 {
            for (mean, x) in mean.iter_mut().zip(point) {
                *mean += x * share;
            }
        }
    }
}

impl Surface {
    /// Four numbers for each face, one for each corner. The fourth of a triangle repeats its third.
    /// Every face has corners of its own, so that the value of an element stops at its edge.
    pub fn numbers(&self, values: &Values) -> Vec<f32> {
        let of_face = |(corners, owner): (&[u32; 4], &u32)| match values.is_at_nodes {
            false => [values.numbers[*owner as usize]; 4],
            true => own(corners).map(|node| values.numbers[node as usize]),
        };
        self.corners
            .iter()
            .zip(&self.owner)
            .flat_map(of_face)
            .collect()
    }

    /// The places of the corners, in the order of [`Surface::numbers`].
    pub fn places(&self, points: &[[f32; 3]]) -> Vec<f32> {
        let of_face = |corners: &[u32; 4]| own(corners).map(|node| points[node as usize]);
        self.corners.iter().flat_map(of_face).flatten().collect()
    }
}

pub(crate) fn own(corners: &[u32; 4]) -> [u32; 4] {
    match corners[3] {
        NONE => [corners[0], corners[1], corners[2], corners[2]],
        _ => *corners,
    }
}
