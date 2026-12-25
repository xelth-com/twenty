//! The sort of PostgreSQL 16 (`src/include/lib/sort_template.h`). It is not stable, and `ts_rank` shows it: of the
//! equal words of a query only the one this sort puts first is kept, and that one may or may not look for a prefix.
//! Licence of the original: `data/POSTGRESQL-LICENSE`.
//!
//! Portions Copyright (c) 1996-2023, PostgreSQL Global Development Group
//! Portions Copyright (c) 1992-1994, Regents of the University of California

use std::cmp::Ordering;

fn median<T>(items: &[T], [a, b, c]: [usize; 3], compare: &impl Fn(&T, &T) -> Ordering) -> usize {
    let order = |x: usize, y: usize| compare(&items[x], &items[y]);
    if order(a, b).is_lt() {
        if order(b, c).is_lt() {
            b
        } else if order(a, c).is_lt() {
            c
        } else {
            a
        }
    } else if order(b, c).is_gt() {
        b
    } else if order(a, c).is_lt() {
        a
    } else {
        c
    }
}

fn pivot<T>(items: &[T], compare: &impl Fn(&T, &T) -> Ordering) -> usize {
    let count = items.len();
    let (mut left, mut middle, mut right) = (0, count / 2, count - 1);
    if count == 7 {
        return middle;
    }
    if count > 40 {
        let step = count / 8;
        left = median(items, [left, left + step, left + 2 * step], compare);
        middle = median(items, [middle - step, middle, middle + step], compare);
        right = median(items, [right - 2 * step, right - step, right], compare);
    }
    median(items, [left, middle, right], compare)
}

/// Swaps the first `count` items of the range with its last `count`.
fn swap_ends<T>(items: &mut [T], count: usize) {
    let from = items.len() - count;
    for at in 0..count {
        items.swap(at, from + at);
    }
}

pub(crate) fn sort<T>(items: &mut [T], compare: &impl Fn(&T, &T) -> Ordering) {
    let count = items.len();
    if count < 7 {
        for from in 1..count {
            let mut at = from;
            while at > 0 && compare(&items[at - 1], &items[at]).is_gt() {
                items.swap(at, at - 1);
                at -= 1;
            }
        }
        return;
    }
    if items
        .windows(2)
        .all(|pair| compare(&pair[0], &pair[1]).is_le())
    {
        return;
    }
    items.swap(0, pivot(items, compare));
    // `..equal_low` and `equal_high..` are equal to the pivot; `high` is one past the original's `pc`
    let (mut equal_low, mut low) = (1, 1);
    let (mut high, mut equal_high) = (count, count);
    loop {
        while low < high {
            let order = compare(&items[low], &items[0]);
            if order.is_gt() {
                break;
            }
            if order.is_eq() {
                items.swap(equal_low, low);
                equal_low += 1;
            }
            low += 1;
        }
        while low < high {
            let order = compare(&items[high - 1], &items[0]);
            if order.is_lt() {
                break;
            }
            if order.is_eq() {
                equal_high -= 1;
                items.swap(high - 1, equal_high);
            }
            high -= 1;
        }
        if low >= high {
            break;
        }
        items.swap(low, high - 1);
        low += 1;
        high -= 1;
    }
    let below = low - equal_low;
    let above = equal_high - high;
    swap_ends(&mut items[..low], equal_low.min(below));
    swap_ends(&mut items[low..], above.min(count - equal_high));
    sort(&mut items[..below], compare);
    sort(&mut items[count - above..], compare);
}

#[cfg(test)]
mod tests {
    use super::sort;

    #[test]
    fn items_are_sorted_and_none_is_lost() {
        let mut state = 7_u32;
        for count in 0..200_usize {
            let mut items: Vec<(u32, usize)> = (0..count)
                .map(|at| {
                    state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    ((state >> 16) % 23, at)
                })
                .collect();
            sort(&mut items, &|a, b| a.0.cmp(&b.0));
            assert!(items.windows(2).all(|pair| pair[0].0 <= pair[1].0));
            let mut places: Vec<usize> = items.iter().map(|item| item.1).collect();
            places.sort_unstable();
            assert!(places.into_iter().eq(0..count));
        }
    }
}
