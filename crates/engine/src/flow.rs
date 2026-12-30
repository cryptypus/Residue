//! How the pieces of a function are drawn: from top to bottom, and the ways back at the side.

pub const WIDE: i32 = 340;
const GAP_X: i32 = 28;
const GAP_Y: i32 = 44;
/// So many next to each other. More of them go on below.
const MOST_BESIDE: usize = 12;
/// Lanes for the ways back, next to everything else.
const LANES: usize = 12;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flow {
    pub width: i32,
    pub height: i32,
    /// The top left corner of each piece.
    pub spots: Vec<(i32, i32)>,
    /// For every way in the order they came in, whether it leads back up.
    pub backs: Vec<bool>,
}

fn middle(near: &[usize], x: &[f64], otherwise: f64) -> f64 {
    if near.is_empty() { otherwise } else { near.iter().map(|other| x[*other]).sum::<f64>() / near.len() as f64 }
}

/// Each one moves to the middle of what it belongs to, as far as its neighbours let it.
fn settle(layer: &mut [usize], near: &[Vec<usize>], x: &mut [f64]) {
    let step = f64::from(WIDE + GAP_X);
    let mut wishes: Vec<(f64, usize)> = layer.iter().map(|spot| (middle(&near[*spot], x, x[*spot]), *spot)).collect();
    wishes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut least = f64::NEG_INFINITY;
    let mut off = 0.0;
    for (place, (wish, spot)) in wishes.iter().enumerate() {
        layer[place] = *spot;
        x[*spot] = wish.max(least);
        least = x[*spot] + step;
        off += x[*spot] - wish;
    }
    // Pushing goes to the right only, so half of it is taken back.
    off /= wishes.len().max(1) as f64;
    layer.iter().for_each(|spot| x[*spot] -= off);
}

/// `ways` has the numbers of the pieces that each one leads to. It begins at the piece `first`.
pub fn lay(first: usize, heights: &[i32], ways: &[Vec<usize>]) -> Flow {
    let count = heights.len();
    if count == 0 {
        return Flow::default();
    }
    // The ways that lead back to something that is still open. Without them there are no circles.
    let mut backs: Vec<Vec<bool>> = ways.iter().map(|ways| vec![false; ways.len()]).collect();
    let (mut is_known, mut is_open, mut order) = (vec![false; count], vec![false; count], Vec::with_capacity(count));
    for start in std::iter::once(first).chain(0..count) {
        if is_known[start] {
            continue;
        }
        (is_known[start], is_open[start]) = (true, true);
        let mut stack = vec![(start, 0)];
        while let Some((spot, next)) = stack.last_mut() {
            let (from, way) = (*spot, *next);
            *next += 1;
            match ways[from].get(way) {
                None => { is_open[from] = false; order.push(from); stack.pop(); }
                Some(to) if is_open[*to] => backs[from][way] = true,
                Some(to) if !is_known[*to] => { (is_known[*to], is_open[*to]) = (true, true); stack.push((*to, 0)); }
                Some(_) => {}
            }
        }
    }
    let mut layer_of = vec![0usize; count];
    for from in order.into_iter().rev() {
        for (to, is_back) in ways[from].iter().zip(&backs[from]) {
            if !is_back {
                layer_of[*to] = layer_of[*to].max(layer_of[from] + 1);
            }
        }
    }
    let mut whole: Vec<Vec<usize>> = vec![vec![]; layer_of.iter().max().map_or(0, |most| most + 1)];
    (0..count).for_each(|spot| whole[layer_of[spot]].push(spot));
    let mut layers: Vec<Vec<usize>> = whole.iter().flat_map(|layer| layer.chunks(MOST_BESIDE)).map(<[usize]>::to_vec).collect();

    let (mut above, mut below) = (vec![vec![]; count], vec![vec![]; count]);
    for from in 0..count {
        for (to, _) in ways[from].iter().zip(&backs[from]).filter(|(_, is_back)| !**is_back) {
            above[*to].push(from);
            below[from].push(*to);
        }
    }
    let mut x = vec![0.0; count];
    for layer in &layers {
        layer.iter().enumerate().for_each(|(place, spot)| x[*spot] = f64::from(WIDE + GAP_X) * place as f64);
    }
    for _ in 0..4 {
        layers.iter_mut().skip(1).for_each(|layer| settle(layer, &above, &mut x));
        layers.iter_mut().rev().skip(1).for_each(|layer| settle(layer, &below, &mut x));
    }
    layers.iter_mut().skip(1).for_each(|layer| settle(layer, &above, &mut x));

    let left = x.iter().copied().fold(f64::INFINITY, f64::min);
    let mut spots: Vec<(i32, i32)> = x.iter().map(|x| ((x - left).round() as i32, 0)).collect();
    let mut y = 0;
    for layer in &layers {
        layer.iter().for_each(|spot| spots[*spot].1 = y);
        y += layer.iter().map(|spot| heights[*spot]).max().unwrap_or(0) + GAP_Y;
    }
    let lanes = backs.iter().flatten().filter(|is_back| **is_back).count().min(LANES) as i32;
    Flow {
        width: spots.iter().map(|(x, _)| x + WIDE).max().unwrap_or(0) + if lanes > 0 { 14 + lanes * 8 } else { 0 },
        height: y - GAP_Y,
        spots,
        backs: backs.into_iter().flatten().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loop_goes_down_once_and_back_at_the_side() {
        let flow = lay(0, &[44; 4], &[vec![1], vec![2, 3], vec![1], vec![]]);
        assert_eq!(flow.spots.iter().map(|(_, y)| y / 88).collect::<Vec<_>>(), [0, 1, 2, 2]);
        assert_eq!(flow.backs, [false, false, false, true]);
        assert!(flow.spots.iter().all(|(x, y)| *x >= 0 && *y >= 0 && x + WIDE <= flow.width && y + 44 <= flow.height));
    }

    #[test]
    fn nothing_lies_on_something_else() {
        let ways: Vec<Vec<usize>> = (0..5000).map(|at| [at * 2 + 1, at * 2 + 2, if at % 7 == 0 { at >> 2 } else { usize::MAX }].into_iter().filter(|to| *to < 5000).collect()).collect();
        let heights: Vec<i32> = (0..5000).map(|at| 44 + at % 9 * 16).collect();
        let flow = lay(0, &heights, &ways);
        let mut rows = std::collections::BTreeMap::<i32, Vec<i32>>::new();
        flow.spots.iter().for_each(|(x, y)| rows.entry(*y).or_default().push(*x));
        assert!(rows.values_mut().all(|row| { row.sort_unstable(); row.len() <= MOST_BESIDE && row.windows(2).all(|pair| pair[1] - pair[0] >= WIDE) }));
        let ends: std::collections::BTreeMap<i32, i32> = flow.spots.iter().zip(&heights).map(|((_, y), high)| (*y, y + high)).collect();
        assert!(ends.keys().skip(1).zip(ends.values()).all(|(next, end)| next > end));
    }
}
