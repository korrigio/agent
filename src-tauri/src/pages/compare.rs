//! Finds out which pages differ between two versions of a document. Pages are matched by what they look like, so this works
//! for scans, formulas and drawings as well, and a page that was added or removed does not make all later ones differ.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::PageSize;

/// Cells of a grid in each direction. On a slide a cell is about as high as a line of text.
const CELLS: usize = 32;

/// Rows at the upper and at the lower edge where the numbers of pages are.
const MARGIN: usize = 3;

/// A larger box says nothing about where to look, in thousandths of the page.
const LARGEST_BOX: u32 = 600;

/// All of a page, in the unit of `Area`.
pub(super) const WHOLE: u32 = 1000;

/// A part of a page in thousandths of its width and height, so that it does not depend on the size in which it is shown.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Type)]
pub struct Area {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    /// The part of it that is on the page.
    pub fn on_page(self) -> Self {
        let (left, top) = (self.left.min(WHOLE), self.top.min(WHOLE));
        Self {
            left,
            top,
            width: self.width.min(WHOLE - left),
            height: self.height.min(WHOLE - top),
        }
    }
}

/// What a page looks like: enough to compare it, and much less than a picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    size: PageSize,
    /// The content of each cell, row by row.
    cells: Vec<u32>,
    /// How bright each cell is.
    light: Vec<u8>,
    /// Something on the page could not be drawn.
    pub(super) incomplete: bool,
}

impl Look {
    /// `pixels` has four bytes for each one, row by row.
    pub(super) fn new(size: PageSize, pixels: &[u8], width: usize, incomplete: bool) -> Self {
        let height = pixels.len() / 4 / width;
        let mut cells = vec![0x811c_9dc5_u32; CELLS * CELLS];
        let mut light = vec![(0_u64, 0_u64); CELLS * CELLS];
        for (place, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (place % width, place / width);
            let cell = y * CELLS / height * CELLS + x * CELLS / width;
            for byte in &pixel[..3] {
                // FNV-1a, which is the same in both processes and in every version of the app.
                cells[cell] = (cells[cell] ^ u32::from(*byte)).wrapping_mul(0x0100_0193);
                light[cell].0 += u64::from(*byte);
            }
            light[cell].1 += 3;
        }
        let mean = |(sum, count): (u64, u64)| (sum / count.max(1)) as u8;
        Self {
            size,
            cells,
            light: light.into_iter().map(mean).collect(),
            incomplete,
        }
    }

    /// Without the rows where the number of the page is.
    fn body(&self) -> &[u32] {
        &self.cells[MARGIN * CELLS..(CELLS - MARGIN) * CELLS]
    }

    /// How much each cell stands out from most of the page. It is the same for dark text on a light page and the other way
    /// round.
    fn contrast(&self) -> Vec<u32> {
        let mut counts = [0; 256];
        for light in &self.light {
            counts[usize::from(*light)] += 1;
        }
        let most = (0..256).max_by_key(|light| counts[*light]).unwrap_or(0) as i32;
        let light = self.light.iter();
        light
            .map(|light| (i32::from(*light) - most).unsigned_abs())
            .collect()
    }
}

/// A page of the old and one of the new version, counted from 0. One of them is missing for a page that was added or
/// removed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pair {
    old: Option<usize>,
    new: Option<usize>,
    is_same: bool,
}

/// Which page became which, in their order.
fn pairs(old: &[Look], new: &[Look]) -> Vec<Pair> {
    let is_same = |(i, j): (usize, usize)| {
        let (one, other) = (&old[i], &new[j]);
        // Otherwise a new slide would mark every later one because of its number.
        one.size == other.size
            && (one.cells == other.cells || (i != j && one.body() == other.body()))
    };
    let mut pairs = Vec::new();
    let mut begin = (0, 0);
    let same = longest(old.len(), new.len(), is_same);
    for anchor in same.into_iter().map(Some).chain([None]) {
        let end = anchor.unwrap_or((old.len(), new.len()));
        pair_up(old, new, begin, end, &mut pairs);
        if let Some((i, j)) = anchor {
            pairs.push(Pair {
                old: Some(i),
                new: Some(j),
                is_same: true,
            });
            begin = (i + 1, j + 1);
        }
    }
    pairs
}

/// The most pairs that are the same and in the same order.
fn longest(
    old: usize,
    new: usize,
    is_same: impl Fn((usize, usize)) -> bool,
) -> Vec<(usize, usize)> {
    let mut left = vec![vec![0_u32; new + 1]; old + 1];
    for i in (0..old).rev() {
        for j in (0..new).rev() {
            left[i][j] = match is_same((i, j)) {
                true => left[i + 1][j + 1] + 1,
                false => left[i + 1][j].max(left[i][j + 1]),
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut found = Vec::new();
    while i < old && j < new {
        if is_same((i, j)) {
            found.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if left[i + 1][j] >= left[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    found
}

/// Pairs as many pages as possible between two that are the same: those that look most alike, in their order.
fn pair_up(
    old: &[Look],
    new: &[Look],
    (first_old, first_new): (usize, usize),
    (end_old, end_new): (usize, usize),
    pairs: &mut Vec<Pair>,
) {
    let contrasts = |looks: &[Look]| looks.iter().map(Look::contrast).collect::<Vec<_>>();
    let (before, after) = (
        contrasts(&old[first_old..end_old]),
        contrasts(&new[first_new..end_new]),
    );
    let (rows, columns) = (before.len(), after.len());
    // How many pairs, and how alike they are.
    let mut best = vec![vec![(0_u32, 0_u32); columns + 1]; rows + 1];
    let mut alike = vec![vec![0; columns]; rows];
    for i in (0..rows).rev() {
        for j in (0..columns).rev() {
            alike[i][j] = likeness(&before[i], &after[j]);
            let (count, sum) = best[i + 1][j + 1];
            let paired = (count + 1, sum + alike[i][j]);
            best[i][j] = paired.max(best[i + 1][j]).max(best[i][j + 1]);
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < rows || j < columns {
        let is_pair = i < rows && j < columns && {
            let (count, sum) = best[i + 1][j + 1];
            best[i][j] == (count + 1, sum + alike[i][j])
        };
        let is_removed = !is_pair && i < rows && (j == columns || best[i][j] == best[i + 1][j]);
        pairs.push(Pair {
            old: (is_pair || is_removed).then_some(first_old + i),
            new: (!is_removed).then_some(first_new + j),
            is_same: false,
        });
        i += usize::from(is_pair || is_removed);
        j += usize::from(!is_removed);
    }
}

/// From 0 for nothing in common to 1000.
fn likeness(one: &[u32], other: &[u32]) -> u32 {
    let both = one.iter().zip(other);
    let apart: u32 = both.map(|(a, b)| a.abs_diff(*b)).sum();
    match one.iter().chain(other).sum::<u32>() {
        0 => 1000,
        all => 1000 - (u64::from(apart) * 1000 / u64::from(all)) as u32,
    }
}

/// One version of a page.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
pub struct Side {
    /// Counted from 1.
    pub page: u32,
    pub size: PageSize,
}

/// A page that is not the same in both versions. One of them is missing if it was added or removed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
pub struct Difference {
    pub before: Option<Side>,
    pub after: Option<Side>,
    /// Where they differ, if that helps to find it.
    pub area: Option<Area>,
}

/// All pages that differ, in their order, and the numbers of pages in the new version that look the same but on which
/// something could not be drawn.
pub fn differences(old: &[Look], new: &[Look]) -> (Vec<Difference>, Vec<u32>) {
    let (mut differences, mut uncertain) = (Vec::new(), Vec::new());
    for pair in pairs(old, new) {
        let (before, after) = (pair.old.map(|at| &old[at]), pair.new.map(|at| &new[at]));
        if pair.is_same {
            if let Some(at) = pair.new
                && before.into_iter().chain(after).any(|look| look.incomplete)
            {
                uncertain.push(at as u32 + 1);
            }
            continue;
        }
        let side = |at: Option<usize>, looks: &[Look]| {
            at.map(|at| Side {
                page: at as u32 + 1,
                size: looks[at].size,
            })
        };
        differences.push(Difference {
            before: side(pair.old, old),
            after: side(pair.new, new),
            area: Option::zip(before, after).and_then(|(old, new)| differing(old, new)),
        });
    }
    (differences, uncertain)
}

/// The box around everything that differs. Nothing if it would not help to find it.
fn differing(old: &Look, new: &Look) -> Option<Area> {
    if old.size != new.size {
        return None;
    }
    let cells = old.cells.iter().zip(&new.cells).enumerate();
    let differing: Vec<(usize, usize)> = cells
        .filter(|(_, (old, new))| old != new)
        .map(|(place, _)| (place % CELLS, place / CELLS))
        .collect();
    let edges = |of: fn(&(usize, usize)) -> usize| {
        let (least, most) = (
            differing.iter().map(of).min()?,
            differing.iter().map(of).max()?,
        );
        let at = |cell: usize| (cell as u32 * WHOLE) / CELLS as u32;
        Some((at(least), at(most + 1) - at(least)))
    };
    let ((left, width), (top, height)) = (edges(|cell| cell.0)?, edges(|cell| cell.1)?);
    (width * height <= LARGEST_BOX * WHOLE).then_some(Area {
        left,
        top,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: PageSize = (640, 320);

    /// A white page of 64 x 32 points with black ones at these places.
    fn page(black: &[(usize, usize)]) -> Look {
        colored(255, 0, black)
    }

    fn colored(paper: u8, ink: u8, places: &[(usize, usize)]) -> Look {
        let mut pixels = vec![paper; 64 * 32 * 4];
        for (x, y) in places {
            pixels[(y * 64 + x) * 4..][..4].fill(ink);
        }
        Look::new(SIZE, &pixels, 64, false)
    }

    /// A page with a pattern of its own, and its number at the lower edge.
    fn slide(topic: usize, number: usize) -> Look {
        page(&text(topic, number))
    }

    fn text(topic: usize, number: usize) -> Vec<(usize, usize)> {
        let lines = (0..12).map(|line| (8 + (topic * 7 + line * topic) % 40, 5 + line * 2));
        lines.chain([(60 - number, 31)]).collect()
    }

    /// "1=1" for the same page, "2~3" for a changed one, "4-" for a removed and "+4" for an added one.
    fn found(old: &[Look], new: &[Look]) -> String {
        let one = |pair: &Pair| match (pair.old, pair.new) {
            (Some(old), Some(new)) => {
                format!(
                    "{}{}{}",
                    old + 1,
                    if pair.is_same { "=" } else { "~" },
                    new + 1
                )
            }
            (Some(old), None) => format!("{}-", old + 1),
            (None, Some(new)) => format!("+{}", new + 1),
            (None, None) => unreachable!(),
        };
        let found: Vec<_> = pairs(old, new).iter().map(one).collect();
        found.join(" ")
    }

    fn deck(topics: &[usize]) -> Vec<Look> {
        let numbered = topics.iter().enumerate();
        numbered.map(|(at, topic)| slide(*topic, at)).collect()
    }

    #[test]
    fn finds_changed_added_and_removed_pages() {
        for (new, expected) in [
            (vec![1, 2, 3, 4], "1=1 2=2 3=3 4=4"),
            (vec![1, 9, 3, 4], "1=1 2~2 3=3 4=4"),
            (vec![1, 9, 2, 3, 4], "1=1 +2 2=3 3=4 4=5"),
            (vec![1, 3, 4], "1=1 2- 3=2 4=3"),
            (vec![9, 1, 2, 3], "+1 1=2 2=3 3=4 4-"),
            (vec![2, 3, 4, 9], "1- 2=1 3=2 4=3 +4"),
            (vec![], "1- 2- 3- 4-"),
        ] {
            assert_eq!(
                found(&deck(&[1, 2, 3, 4]), &deck(&new)),
                expected,
                "{new:?}"
            );
        }
        assert_eq!(found(&[], &deck(&[1])), "+1");
        assert_eq!(found(&deck(&[1]), &deck(&[2])), "1~1");
    }

    #[test]
    fn a_changed_page_is_found_beside_a_new_one() {
        let old = deck(&[1, 2, 3]);
        let mut changed = text(2, 2);
        changed.truncate(11);
        let new = [slide(1, 0), slide(9, 1), page(&changed), slide(3, 3)];
        assert_eq!(found(&old, &new), "1=1 +2 2~3 3=4");
        // The same the other way round.
        assert_eq!(found(&new, &old), "1=1 2- 3~2 4=3");
    }

    #[test]
    fn finds_the_new_page_when_every_other_one_got_another_colour() {
        let dark = |topic, number| colored(40, 230, &text(topic, number));
        let light = |topic, number| colored(200, 10, &text(topic, number));
        let old = [light(1, 0), light(2, 1), light(5, 2)];
        let new = [light(1, 0), light(9, 1), light(2, 2), light(5, 3)];
        assert_eq!(found(&old, &new), "1=1 +2 2=3 3=4");
        let new = [1, 9, 2, 5].iter().enumerate();
        let new: Vec<_> = new.map(|(at, topic)| dark(*topic, at)).collect();
        assert_eq!(found(&old, &new), "1~1 +2 2~3 3~4");
    }

    #[test]
    fn a_number_in_the_margin_only_counts_on_a_page_that_stayed_in_its_place() {
        assert_eq!(found(&[slide(1, 0)], &[slide(1, 7)]), "1~1");
        let new = [slide(9, 0), slide(1, 7)];
        assert_eq!(found(&[slide(1, 0)], &new), "+1 1=2");
    }

    #[test]
    fn pages_of_different_size_are_never_the_same() {
        let empty = [page(&[])];
        let high = [Look {
            size: (320, 640),
            ..page(&[])
        }];
        assert_eq!(found(&empty, &high), "1~1");
        assert_eq!(differing(&empty[0], &high[0]), None);
    }

    #[test]
    fn frames_what_differs() {
        let (old, new) = (page(&[(4, 4), (20, 10)]), page(&[(4, 4), (28, 13)]));
        let area = differing(&old, &new).unwrap();
        // The cells 10 to 14 of 32, and the rows 10 to 13.
        assert_eq!((area.left, area.top), (312, 312));
        assert_eq!((area.width, area.height), (156, 125));
        assert_eq!(differing(&old, &old), None);
        // Nearly everything.
        assert_eq!(differing(&page(&[]), &page(&[(0, 0), (63, 31)])), None);
    }

    #[test]
    fn an_area_stays_on_the_page() {
        let area = |left, top, width, height| Area {
            left,
            top,
            width,
            height,
        };
        let all = u32::MAX;
        assert_eq!(area(900, 5000, all, all).on_page(), area(900, 1000, 100, 0));
        assert_eq!(area(1, 2, 3, 4).on_page(), area(1, 2, 3, 4));
    }
}
