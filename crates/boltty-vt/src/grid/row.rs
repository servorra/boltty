// Modified by the Boltty project; see FORK.md in this crate.
//! Defines the Row type which makes up lines in the grid.

use std::cmp::{max, min};
use std::ops::{Bound, Index, IndexMut, RangeBounds};
use std::ptr;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize, Serializer, ser::SerializeStruct};

use crate::faults;
use crate::grid::GridCell;
use crate::index::Column;
use crate::term::cell::{Flags, ResetDiscriminant};

/// A row in the grid.
///
/// A row is either full, with every cell stored, or trimmed: its trailing run of equal cells is dropped except for the
/// first of them, and every cell past the stored ones reads as that last stored one. Reading works the same on both. A
/// write makes a trimmed row full again first. Rows of the history are trimmed (`Grid::trim_history`), where most of them
/// end in blanks.
#[derive(Default, Clone, Debug)]
#[cfg_attr(feature = "serde", derive(Deserialize))]
#[cfg_attr(feature = "serde", serde(from = "FullRow<T>"))]
pub struct Row<T> {
    /// The stored cells: never more than `columns`, and at least one unless the row has no columns.
    inner: Vec<T>,

    /// Maximum number of occupied entries.
    ///
    /// This is the upper bound on the number of elements in the row, which have been modified
    /// since the last reset. All cells after this point are guaranteed to be equal.
    pub(crate) occ: u32,

    /// The row's width, stored cells or not.
    columns: u32,
}

/// A row as it is serialized: every cell, whether the row was trimmed or not.
#[cfg(feature = "serde")]
#[derive(Deserialize)]
#[serde(rename = "Row")]
struct FullRow<T> {
    inner: Vec<T>,
    occ: usize,
}

#[cfg(feature = "serde")]
impl<T> From<FullRow<T>> for Row<T> {
    fn from(row: FullRow<T>) -> Self {
        Row::from_vec(row.inner, row.occ)
    }
}

/// Every cell of a row, the ones it does not store included.
#[cfg(feature = "serde")]
struct AllCells<'a, T>(&'a Row<T>);

#[cfg(feature = "serde")]
impl<T: Serialize> Serialize for AllCells<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq((0..self.0.len()).map(|column| &self.0[Column(column)]))
    }
}

#[cfg(feature = "serde")]
impl<T: Serialize> Serialize for Row<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut row = serializer.serialize_struct("Row", 2)?;
        row.serialize_field("inner", &AllCells(self))?;
        row.serialize_field("occ", &self.occ)?;
        row.end()
    }
}

impl<T: PartialEq> PartialEq for Row<T> {
    fn eq(&self, other: &Self) -> bool {
        self.columns == other.columns && (0..self.len()).all(|column| self[Column(column)] == other[Column(column)])
    }
}

impl<T: Default> Row<T> {
    /// Create a new terminal row.
    ///
    /// Ideally the `template` should be `Copy` in all performance sensitive scenarios.
    pub fn new(columns: usize) -> Row<T> {
        debug_assert!(columns >= 1);

        let mut inner: Vec<T> = Vec::with_capacity(columns);

        // This is a slightly optimized version of `std::vec::Vec::resize`.
        unsafe {
            let mut ptr = inner.as_mut_ptr();

            for _ in 1..columns {
                ptr::write(ptr, T::default());
                ptr = ptr.offset(1);
            }
            ptr::write(ptr, T::default());

            inner.set_len(columns);
        }

        Row { inner, occ: 0, columns: columns as u32 }
    }

    /// A new row of blank cells that stores only one of them.
    pub fn blank(columns: usize) -> Row<T> {
        debug_assert!(columns >= 1);

        Row { inner: vec![T::default()], occ: 0, columns: columns as u32 }
    }

    /// Increase the number of columns in the row.
    #[inline]
    pub fn grow(&mut self, columns: usize)
    where
        T: Clone + PartialEq,
    {
        if self.len() >= columns {
            return;
        }

        // The new cells are blank. When the last stored cell is too, they read as that one.
        if self.inner.last().is_none_or(|last| *last != T::default()) {
            self.fill();

            // The cells the row had may differ from the new ones, so none of them may be taken for untouched.
            self.occ = self.columns;
            self.inner.resize_with(columns, T::default);
        }

        self.columns = columns as u32;
    }

    /// Reduce the number of columns in the row.
    ///
    /// This will return all non-empty cells that were removed.
    pub fn shrink(&mut self, columns: usize) -> Option<Vec<T>>
    where
        T: GridCell,
    {
        if self.len() <= columns {
            return None;
        }

        // Only cells that read as the last stored one go away, and they are empty.
        if (1..=columns).contains(&self.inner.len()) && self.inner[self.inner.len() - 1].is_empty() {
            self.columns = columns as u32;
            self.occ = min(self.occ, self.columns);
            return None;
        }

        // Split off cells for a new row.
        self.fill();
        let mut new_row = self.inner.split_off(columns);
        let index = new_row.iter().rposition(|c| !c.is_empty()).map_or(0, |i| i + 1);
        new_row.truncate(index);

        self.columns = columns as u32;
        self.occ = min(self.occ, self.columns);

        if new_row.is_empty() { None } else { Some(new_row) }
    }

    /// Reset all cells in the row to the `template` cell.
    #[inline]
    pub fn reset<D>(&mut self, template: &T)
    where
        T: ResetDiscriminant<D> + GridCell,
        D: PartialEq,
    {
        debug_assert!(!self.inner.is_empty());

        let len = self.inner.len();
        if self.is_trimmed() {
            // The row is about to be written: give it all its cells, whatever it stored.
            let mut blank = T::default();
            blank.reset(template);
            self.inner = vec![blank; self.columns as usize];
            self.occ = 0;
            return;
        }

        // Mark all cells as dirty if template cell changed.
        if self.inner[len - 1].discriminant() != template.discriminant() {
            self.occ = self.columns;
        }

        // Reset every dirty cell in the row.
        for item in &mut self.inner[0..self.occ as usize] {
            item.reset(template);
        }

        self.occ = 0;
    }

    /// How many cells must be stored: all up to the first of the trailing run of equal cells. None when leaving the
    /// others out would save less than an eighth of the row, which is not worth moving it.
    #[inline]
    fn stored_needed(&self) -> Option<usize>
    where
        T: PartialEq,
    {
        let last = self.inner.last()?;
        // The cells after the occupied ones are equal, so a line of text is compared only where it ends.
        let occupied = min(self.occ as usize, self.inner.len());
        debug_assert!(self.inner[occupied..].iter().all(|cell| cell == last));
        let needed = self.inner[..occupied].iter().rposition(|cell| cell != last).map_or(1, |index| index + 2);
        (needed <= self.inner.len() - self.inner.len().div_ceil(8)).then_some(needed)
    }

    /// Trims the row; whether that freed memory. The cells kept move to a buffer of their own size: cutting the old one
    /// short in place would leave thousands of small holes between rows, which the allocator cannot give back.
    pub fn trim(&mut self) -> bool
    where
        T: GridCell + PartialEq,
    {
        if self.is_trimmed() {
            return false;
        }
        self.plant_trim_faults();

        let Some(needed) = self.stored_needed() else { return false };
        self.inner.truncate(needed);
        let mut stored = Vec::with_capacity(needed);
        stored.append(&mut self.inner);
        self.inner = stored;
        true
    }

    /// The faults the gates plant: `trim-wrap` loses the flag of a wrapped line, `trim-coloured` takes every trailing
    /// cell for a blank one.
    #[inline]
    fn plant_trim_faults(&mut self)
    where
        T: GridCell + PartialEq,
    {
        if faults::planted("trim-wrap")
            && let Some(last) = self.inner.last_mut()
        {
            last.flags_mut().remove(Flags::WRAPLINE);
        }
        if faults::planted("trim-coloured") {
            if let Some(needed) = self.stored_needed() {
                self.inner[needed - 1..].fill_with(T::default);
            }
        }
    }
}

#[allow(clippy::len_without_is_empty)]
impl<T> Row<T> {
    #[inline]
    pub fn from_vec(vec: Vec<T>, occ: usize) -> Row<T> {
        Row { columns: vec.len() as u32, inner: vec, occ: occ as u32 }
    }

    /// The row's width in cells, those a trimmed row does not store included.
    #[inline]
    pub fn len(&self) -> usize {
        self.columns as usize
    }

    /// The cells the row stores; the ones after them equal the last.
    #[inline]
    pub(crate) fn stored(&self) -> &[T] {
        &self.inner
    }

    #[inline]
    fn is_trimmed(&self) -> bool {
        self.inner.len() < self.columns as usize
    }

    /// Stores every cell of a trimmed row again.
    #[inline]
    pub(crate) fn fill(&mut self)
    where
        T: Clone,
    {
        if self.is_trimmed() {
            self.fill_trimmed();
        }
    }

    #[cold]
    fn fill_trimmed(&mut self)
    where
        T: Clone,
    {
        if let Some(last) = self.inner.last().cloned() {
            let columns = self.columns as usize;
            self.inner.reserve_exact(columns - self.inner.len());
            self.inner.resize(columns, last);
        }
    }

    #[inline]
    pub fn last_mut(&mut self) -> Option<&mut T>
    where
        T: Clone,
    {
        self.fill();
        self.occ = self.columns;
        self.inner.last_mut()
    }

    #[inline]
    pub fn append(&mut self, vec: &mut Vec<T>)
    where
        T: GridCell,
    {
        self.fill();
        self.occ += vec.len() as u32;
        self.columns += vec.len() as u32;
        self.inner.append(vec);
    }

    #[inline]
    pub fn append_front(&mut self, mut vec: Vec<T>)
    where
        T: Clone,
    {
        self.fill();
        self.occ += vec.len() as u32;
        self.columns += vec.len() as u32;

        vec.append(&mut self.inner);
        self.inner = vec;
    }

    /// Check if all cells in the row are empty.
    #[inline]
    pub fn is_clear(&self) -> bool
    where
        T: GridCell,
    {
        self.inner.iter().all(GridCell::is_empty)
    }

    #[inline]
    pub fn front_split_off(&mut self, at: usize) -> Vec<T>
    where
        T: Clone,
    {
        self.fill();
        self.occ = self.occ.saturating_sub(at as u32);
        self.columns -= at as u32;

        let mut split = self.inner.split_off(at);
        std::mem::swap(&mut split, &mut self.inner);
        split
    }

    /// The cells of `range`, to be written.
    #[inline]
    pub fn cells_mut(&mut self, range: impl RangeBounds<Column>) -> &mut [T]
    where
        T: Clone,
    {
        self.fill();
        let start = match range.start_bound() {
            Bound::Included(column) => column.0,
            Bound::Excluded(column) => column.0 + 1,
            Bound::Unbounded => 0,
        };
        let end = match range.end_bound() {
            Bound::Included(column) => column.0 + 1,
            Bound::Excluded(column) => column.0,
            Bound::Unbounded => self.len(),
        };
        self.occ = max(self.occ, end as u32);
        &mut self.inner[start..end]
    }
}

impl<T> Index<Column> for Row<T> {
    type Output = T;

    #[inline]
    fn index(&self, index: Column) -> &T {
        assert!(index.0 < self.len(), "column {} of a row of {}", index.0, self.len());
        &self.inner[min(index.0, self.inner.len() - 1)]
    }
}

impl<T: Clone> IndexMut<Column> for Row<T> {
    #[inline]
    fn index_mut(&mut self, index: Column) -> &mut T {
        self.occ = max(self.occ, index.0 as u32 + 1);
        // Only the last stored cell stands for others, so a write before it needs no full row.
        if index.0 + 1 >= self.inner.len() {
            self.fill();
        }
        &mut self.inner[index.0]
    }
}
