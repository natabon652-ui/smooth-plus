//! Where the islands go: side by side, the whole row in the middle of the screen.

use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item<K> {
    pub kind: K,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<K> {
    pub kind: K,
    pub x: f32,
    pub w: f32,
}

/// A row of islands, centred as a whole.
pub fn row<K: Copy>(items: &[Item<K>], width: f32, gap: f32) -> Vec<Placed<K>> {
    let total = items.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let mut x = ((width - total) / 2.0).round();
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(Placed { kind: i.kind, x, w: i.w });
        x += i.w + gap;
    }
    out
}

/// Shift the row so that one island is in the middle of the screen, as far as the others still fit.
pub fn centre_on<K: Copy + PartialEq>(row: &mut [Placed<K>], who: K, width: f32, margin: f32) {
    let (Some(p), Some(first), Some(last)) = (row.iter().find(|p| p.kind == who), row.first(), row.last()) else { return };
    let (least, most) = (margin - first.x, width - margin - last.x - last.w);
    if least > most {
        return;
    }
    let by = ((width - p.w) / 2.0 - p.x).round().clamp(least, most);
    row.iter_mut().for_each(|p| p.x += by);
}

/// One island of a row takes a different width and the others make room for it. `hold` says which
/// point of it stays where it was: 0 is the left edge, 1 the right one. Who no longer fits is left out.
pub fn grow<K: Copy + PartialEq>(row: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let (old, last) = (row[at], (width - margin - w).max(margin));
    // While there is room for everybody it rather moves over a little than pushes somebody out.
    let side = |r: &[Placed<K>]| r.iter().map(|p| p.w + gap).sum::<f32>();
    let (first, most) = (margin + side(&row[..at]), width - margin - side(&row[at + 1..]) - w);
    let x = (old.x + (old.w - w) * hold).round();
    let x = if first <= most {
        x.clamp(first, most)
    } else {
        // Not everybody fits. It still lies over its old place, and there where the fewest have to go.
        let near = |k: usize| margin + side(&row[at - k..at]);
        let far = |k: usize| width - margin - side(&row[at + 1..=at + k]) - w;
        let (low, high) = ((old.x + old.w - w).max(margin), old.x.min(last));
        let stay = |x: f32| {
            let fit = |v: &mut dyn Iterator<Item = &Placed<K>>, mut room: f32| {
                v.take_while(|p| {
                    room -= p.w + gap;
                    room > -0.01
                })
                .count()
            };
            fit(&mut row[..at].iter().rev(), x - margin) + fit(&mut row[at + 1..].iter(), width - margin - x - w)
        };
        let x = x.clamp(margin, last);
        let others = (1..=at).map(near).chain((1..row.len() - at).map(far)).filter(|x| (low..=high).contains(x));
        others.fold(x, |best, o| {
            let (a, b) = (stay(best), stay(o));
            if b > a || b == a && (o - x).abs() < (best - x).abs() { o } else { best }
        })
    };
    let new = Placed { x, w, ..old };
    let mut out = vec![new];
    let mut x = new.x;
    for p in row[..at].iter().rev() {
        x -= gap + p.w;
        if x < margin - 0.01 {
            break;
        }
        out.insert(0, Placed { x, ..*p });
    }
    let mut x = new.x + new.w + gap;
    for p in &row[at + 1..] {
        if x + p.w > width - margin + 0.01 {
            break;
        }
        out.push(Placed { x, ..*p });
        x += p.w + gap;
    }
    out
}

/// How many apps fit. With overflow one slot goes to the "more" button.
pub fn fit_apps(count: usize, slot: f32, pad: f32, room: f32) -> usize {
    let slots = ((room - pad) / slot).floor().max(1.0) as usize;
    if count <= slots {
        count
    } else {
        slots.saturating_sub(1)
    }
}

/// Where a dragged thing belongs, given the centres of all things in order (its own included).
/// A neighbour gives way only once the pointer passes its centre.
pub fn drop_index(centres: &[f32], from: usize, x: f32) -> usize {
    let mut i = from;
    while i + 1 < centres.len() && x > centres[i + 1] {
        i += 1;
    }
    while i > 0 && x < centres[i - 1] {
        i -= 1;
    }
    i
}

pub fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from != to && from < v.len() && to < v.len() {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Move one of the things that can be seen; those that cannot (not in `shown`) keep their places.
pub fn move_shown<T: Copy + PartialEq>(all: &mut [T], shown: &[T], from: usize, to: usize) {
    let mut shown = shown.to_vec();
    move_item(&mut shown, from, to);
    let places: Vec<usize> = (0..all.len()).filter(|n| shown.contains(&all[*n])).collect();
    for (at, x) in places.into_iter().zip(shown) {
        all[at] = x;
    }
}

/// Where a window of that size goes when it is dropped at a point: around it, but never over the
/// edges of `work`, and no larger than that.
pub fn land(size: (f32, f32), at: (f32, f32), work: Rect) -> Rect {
    let (w, h) = (size.0.min(work.w), size.1.min(work.h));
    let within = |v: f32, a: f32, b: f32| v.clamp(a, b.max(a)).round();
    rect(within(at.0 - w / 2.0, work.x, work.right() - w), within(at.1 - h / 2.0, work.y, work.bottom() - h), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_dropped_window_stays_on_its_screen() {
        let work = rect(-1920.0, 360.0, 1920.0, 1040.0);
        assert_eq!(land((800.0, 600.0), (-960.0, 880.0), work), rect(-1360.0, 580.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1919.0, 361.0), work), rect(-1920.0, 360.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1.0, 1399.0), work), rect(-800.0, 800.0, 800.0, 600.0));
        assert_eq!(land((2560.0, 1400.0), (-5.0, 900.0), work), work);
    }
    fn it(k: char, w: f32) -> Item<char> {
        Item { kind: k, w }
    }
    fn even(p: &[Placed<char>]) -> bool {
        p.windows(2).all(|w| (w[1].x - w[0].x - w[0].w - 8.0).abs() < 1e-3)
    }
    #[test]
    fn the_row_is_centred_whatever_is_in_it() {
        for items in [vec![it('p', 230.0)], vec![it('s', 232.0), it('p', 230.0), it('a', 346.0), it('i', 96.0)], vec![it('p', 200.0), it('a', 300.0)]] {
            let p = row(&items, 1920.0, 8.0);
            let last = p.last().unwrap();
            assert!(even(&p) && p.len() == items.len(), "{p:?}");
            assert!((p[0].x - (1920.0 - last.x - last.w)).abs() <= 1.0, "{p:?}");
        }
    }
    #[test]
    fn one_island_can_be_in_the_middle() {
        let mut r = row(&[it('s', 200.0), it('a', 300.0), it('p', 100.0)], 1200.0, 8.0);
        centre_on(&mut r, 'a', 1200.0, 8.0);
        assert!(even(&r) && r[1].x == 450.0, "{r:?}");
        // Too much on one side: as close as the edge allows.
        let mut r = row(&[it('s', 700.0), it('a', 300.0)], 1200.0, 8.0);
        centre_on(&mut r, 'a', 1200.0, 8.0);
        assert!(even(&r) && r[0].x == 8.0, "{r:?}");
        let was = r.clone();
        centre_on(&mut r, 'x', 1200.0, 8.0);
        assert_eq!(r, was);
    }
    #[test]
    fn neighbours_step_back_from_the_one_that_grows() {
        let r = row(&[it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1200.0, 8.0);
        let p = grow(&r, 'p', 400.0, 0.5, 1200.0, 8.0, 8.0);
        assert!(even(&p) && p.len() == 3);
        assert_eq!(p[1].x + 200.0, r[1].x + 100.0, "it stays over the same place");
        // The one at the end grows outwards and nobody has to move.
        let p = grow(&r, 's', 300.0, 1.0, 1200.0, 8.0, 8.0);
        assert_eq!((p[0].x + p[0].w, p[1], p[2]), (r[0].x + r[0].w, r[1], r[2]));
    }
    #[test]
    fn what_grows_stays_on_the_screen() {
        let r = row(&[it('w', 100.0), it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1000.0, 8.0);
        let p = grow(&r, 's', 400.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!(p[0], Placed { kind: 's', x: 8.0, w: 400.0 });
        assert!(even(&p) && p.last().unwrap().x + p.last().unwrap().w <= 992.0);
        assert_eq!(p.iter().map(|p| p.kind).collect::<String>(), "spa", "the outermost gives way");
    }
    #[test]
    fn as_few_as_possible_have_to_go() {
        let r = row(&[it('d', 60.0), it('m', 60.0), it('c', 60.0), it('a', 180.0), it('s', 140.0), it('l', 40.0)], 700.0, 8.0);
        for (n, p) in r.iter().enumerate() {
            let g = grow(&r, p.kind, 400.0, 0.5, 700.0, 8.0, 8.0);
            let own = g.iter().find(|x| x.kind == p.kind).unwrap();
            assert!(even(&g) && g[0].x >= 7.9 && g.last().unwrap().x + g.last().unwrap().w <= 692.1, "{g:?}");
            assert!(own.x <= p.x && own.x + own.w >= p.x + p.w, "it stays over its own place: {p:?} in {own:?}");
            // Any other place would leave no more of them.
            let kept = |x: f32| {
                let (mut l, mut h, mut k) = (x - 8.0, x + 400.0 + 8.0, 1);
                for q in r[..n].iter().rev() {
                    l -= q.w;
                    if l < 8.0 {
                        break;
                    }
                    (l, k) = (l - 8.0, k + 1);
                }
                for q in &r[n + 1..] {
                    h += q.w;
                    if h > 692.0 {
                        break;
                    }
                    (h, k) = (h + 8.0, k + 1);
                }
                k
            };
            let most = (8..=292).map(|x| x as f32).filter(|x| *x <= p.x && x + 400.0 >= p.x + p.w).map(kept).max().unwrap();
            assert_eq!(g.len(), most, "{g:?}");
        }
    }
    #[test]
    fn overflow_keeps_room_for_more() {
        assert_eq!(fit_apps(5, 40.0, 10.0, 210.0), 5);
        assert_eq!(fit_apps(6, 40.0, 10.0, 210.0), 4);
        assert_eq!(fit_apps(3, 40.0, 10.0, 0.0), 0);
    }
    #[test]
    fn neighbours_wait_for_the_pointer() {
        let c = [20.0, 60.0, 100.0, 140.0];
        assert_eq!(drop_index(&c, 1, 95.0), 1);
        assert_eq!(drop_index(&c, 1, 101.0), 2);
        assert_eq!(drop_index(&c, 1, 500.0), 3);
        assert_eq!(drop_index(&c, 3, 19.0), 0);
        let mut v = vec![1, 2, 3, 4];
        move_item(&mut v, 0, 2);
        assert_eq!(v, [2, 3, 1, 4]);
        // 9 is not to be seen.
        let mut v = [1, 9, 2, 3];
        move_shown(&mut v, &[1, 2, 3], 2, 0);
        assert_eq!(v, [3, 9, 1, 2]);
        move_shown(&mut v, &[3, 1, 2], 0, 1);
        assert_eq!(v, [1, 9, 3, 2]);
    }
}
