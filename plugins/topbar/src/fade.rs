//! The glass going over from one look to the next: when the glass of a surface on screen is made anew (something
//! moved behind the dock), the frame on screen is blended into the new one over a moment instead of being swapped.
//!
//! Frames, not just the glass, are blended: a step of the way is one pass over two kept pictures and no painting.
//! What stands on the glass (icons, a highlight, the clock) must not take that moment to change, so the frame to
//! come from is put together pixel by pixel from what is known: where the glass is bare, where it was.
//! Pure, so the rules can be tested without Windows. Pixels are premultiplied BGRA.

/// How long the way takes when the glass looks behind itself every `look` seconds (0: only when a window moves): a
/// second at most, and never longer than until the next look, so with a look every second it never stands still.
pub(crate) fn length_ms(look: u8) -> u32 {
    if look == 0 { 1000 } else { (look as u32 * 1000).min(1000) }
}

/// How far the way is after `ms` of `length` ms, 0..=256. Even steps: one way goes straight over into the next.
pub(crate) fn part(ms: u32, length: u32) -> u32 {
    if length == 0 { 256 } else { (ms.min(length) * 256 / length).min(256) }
}

/// `out` = the picture `k`/256 of the way from `from` to `to`.
pub(crate) fn mix(from: &[u32], to: &[u32], out: &mut [u32], k: u32) {
    let (k, j) = (k.min(256), 256 - k.min(256));
    for ((o, &a), &b) in out.iter_mut().zip(from).zip(to) {
        // two channels at a time: each has 16 bits to grow into
        let rb = ((a & 0x00FF_00FF) * j + (b & 0x00FF_00FF) * k) >> 8 & 0x00FF_00FF;
        let ag = ((a >> 8 & 0x00FF_00FF) * j + (b >> 8 & 0x00FF_00FF) * k) & 0xFF00_FF00;
        *o = rb | ag;
    }
}

/// `now` moved by what `a` differs from `b`, channel by channel (alpha as in `now`).
fn moved(now: u32, a: u32, b: u32) -> u32 {
    let ch = |s: u32| ((now >> s & 255) as i32 + (a >> s & 255) as i32 - (b >> s & 255) as i32).clamp(0, 255) as u32;
    now & 0xFF00_0000 | ch(16) << 16 | ch(8) << 8 | ch(0)
}

/// The frame to come from when the glass changed: `shown` is on screen (itself on the way to `last`, the frame
/// painted before, over the glass `glass_was`); `now` is the new frame, painted over `glass`.
/// - bare glass before and now: what is on screen;
/// - something stood there and is gone (a highlight): gone at once, the new glass;
/// - something stands there that did not (a highlight comes): there at once, over the glass on screen;
/// - something stood there and stands there: what is on screen (an icon stays as it is).
///
/// The soft edge of the corners is not blended.
pub(crate) fn begin(shown: &[u32], last: &[u32], glass_was: &[u32], glass: &[u32], now: &[u32]) -> Vec<u32> {
    (0..now.len())
        .map(|i| {
            let (n, s) = (now[i], shown[i]);
            if n >> 24 != 255 || s >> 24 != 255 {
                return n;
            }
            match (last[i] == glass_was[i], n == glass[i]) {
                (true, true) | (false, false) => s,
                (false, true) => n,
                (true, false) => moved(n, s, glass[i]),
            }
        })
        .collect()
}

/// The dock was painted again on the way (`was`: the frame painted before, `now`: the new one, over the same
/// glass): the frame to come from changes as the painted one did, so only the glass is still on its way.
pub(crate) fn carry(from: &mut [u32], was: &[u32], now: &[u32]) {
    for ((f, &w), &n) in from.iter_mut().zip(was).zip(now) {
        *f = if n >> 24 != 255 || *f >> 24 != 255 { n } else if w == n { *f } else { moved(n, *f, w) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn px(r: u32, g: u32, b: u32) -> u32 {
        0xFF00_0000 | r << 16 | g << 8 | b
    }

    #[test]
    fn the_way_starts_at_one_picture_and_ends_at_the_other() {
        let (a, b) = ([px(10, 200, 0), px(255, 255, 255), 0x8040_2010], [px(250, 0, 100), px(0, 0, 0), 0x8010_2040]);
        let mut out = [0; 3];
        mix(&a, &b, &mut out, 0);
        assert_eq!(out, a);
        mix(&a, &b, &mut out, 256);
        assert_eq!(out, b);
        mix(&a, &b, &mut out, 128);
        assert_eq!(out, [px(130, 100, 50), px(127, 127, 127), 0x8028_2028]);
        // every step is between the two, and no step goes back
        let mut before = a[0];
        for k in 0..=256 {
            mix(&a, &b, &mut out, k);
            assert!((out[0] >> 16 & 255) >= (before >> 16 & 255) && (out[0] >> 8 & 255) <= (before >> 8 & 255), "step {k}");
            before = out[0];
        }
    }

    #[test]
    fn it_takes_a_second_at_most_and_no_longer_than_until_the_next_look() {
        assert_eq!([length_ms(0), length_ms(1), length_ms(2), length_ms(10)], [1000, 1000, 1000, 1000]);
        assert_eq!([part(0, 1000), part(500, 1000), part(1000, 1000), part(5000, 1000)], [0, 128, 256, 256]);
        assert_eq!(part(10, 0), 256, "no way to go: there at once");
    }

    #[test]
    fn only_the_glass_is_on_its_way() {
        let (old, new) = (px(40, 40, 40), px(90, 90, 90)); // the glass before and now
        let (icon, wash_old, wash_new) = (px(200, 10, 10), px(57, 57, 57), px(103, 103, 103));
        // pixel 0: bare glass; 1: an icon; 2: a highlight that left; 3: a highlight that came; 4: a corner's soft edge
        let last = [old, icon, wash_old, old, 0x8020_2020];
        let now = [new, icon, new, wash_new, 0x8040_4040];
        let from = begin(&last, &last, &[old, old, old, old, 0x8020_2020], &[new, new, new, new, 0x8040_4040], &now);
        assert_eq!(from[0], old, "the glass comes from what was on screen");
        assert_eq!(from[1], icon, "an icon is not touched");
        assert_eq!(from[2], new, "what left is gone at once, not in a second");
        assert_eq!(from[3], px(53, 53, 53), "what came is there at once, over the old glass");
        assert_eq!(from[4], now[4], "the soft edge is not blended");
    }

    #[test]
    fn a_way_under_way_goes_on_from_what_is_on_screen() {
        // half way from a to b a third glass comes: the way starts at the half, not at a or b
        let (a, b, c) = ([px(0, 0, 0)], [px(100, 100, 100)], [px(200, 0, 0)]);
        let mut shown = [0];
        mix(&a, &b, &mut shown, 128);
        assert_eq!(begin(&shown, &b, &b, &c, &c), shown);
    }

    /// `cargo test --release -p topbar how_long -- --ignored --nocapture`: what a step costs for a wide dock.
    #[test]
    #[ignore]
    fn how_long_a_step_takes() {
        let n = 1800 * 96;
        let (a, b): (Vec<u32>, Vec<u32>) = ((0..n).map(|i| px(i % 256, 40, 90)).collect(), (0..n).map(|i| px(90, i % 256, 40)).collect());
        let mut out = vec![0; n as usize];
        let t = std::time::Instant::now();
        for k in 0..1000 {
            mix(std::hint::black_box(&a), &b, &mut out, k % 257);
            std::hint::black_box(&mut out);
        }
        println!("a step of 1800x96: {:.3} ms", t.elapsed().as_secs_f64());
        let t = std::time::Instant::now();
        for _ in 0..100 {
            std::hint::black_box(begin(&a, &a, &a, &b, &b));
        }
        println!("the start of a way: {:.3} ms", t.elapsed().as_secs_f64() * 10.0);
    }

    #[test]
    fn a_paint_on_the_way_changes_only_what_it_painted() {
        let (old, new, hot) = (px(40, 40, 40), px(90, 90, 90), px(110, 110, 110));
        let mut from = [old, old, 0x8020_2020];
        // pixel 1 gets a highlight while the glass is on its way from old to new
        carry(&mut from, &[new, new, 0x8040_4040], &[new, hot, 0x8040_4040]);
        assert_eq!(from, [old, px(60, 60, 60), 0x8040_4040]);
    }
}
