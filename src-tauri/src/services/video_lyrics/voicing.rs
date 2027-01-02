//! 假名的浊点和半浊点只有几个像素，识别模型经常把「で」读成「て」。
//! 这里直接看画面：字的右上方有没有两个并排的小点，或者一个小圈。
//! 只把清音换成模型自己也给出的浊音、半浊音读法，不补模型没有读到的字。

use super::reading::{boxes, Glyph, Text};
use image::GrayImage;
use std::ops::Range;

/// 在描边到字色之间取这几档亮度各切一次。小点在其中一档能和笔画、背景分开就够了。
const CUTS: [f32; 4] = [0.25, 0.33, 0.42, 0.5];
/// 字色和描边的亮度至少差这么多，才分得出小点。
const CONTRAST: f32 = 40.0;
/// 字高不到这么多像素时，小点只剩一两个像素，不作判断。
const LEGIBLE: f32 = 20.0;
/// 浊音、半浊音读法在模型的候选里至少要有这么大的概率，再低就当模型没有读到这种写法。
const FLOOR: f32 = 0.01;
/// 浊点的每一个点至少占字高平方的这么多，再小的是噪点。
const DOT: f32 = 0.004;
/// 半浊点中间的空处至少占它外框的这么多。两个浊点连成一片时中间也会围出空隙，但小得多。
const HOLE: f32 = 0.1;

/// 同一个假名的清音、浊音、半浊音写法。返回清音写法，以及自己是第几种。
fn voicing(symbol: &str) -> Option<(char, u8)> {
    let mut chars = symbol.chars();
    let code = chars.next().filter(|_| chars.next().is_none())? as u32;
    // 片假名和平假名的排列相同，相差 0x60。
    let shift = if (0x30a1..=0x30f6).contains(&code) {
        0x60
    } else {
        0
    };
    let (first, group) = match code - shift {
        // 「う」的浊音排在假名表的最后，不挨着它。
        0x3046 => return Some((char::from_u32(code)?, 0)),
        0x3094 => return Some((char::from_u32(code - 0x4e)?, 1)),
        0x304b..=0x3062 => (0x304b, 2),
        0x3064..=0x3069 => (0x3064, 2),
        0x306f..=0x307d => (0x306f, 3),
        _ => return None,
    };
    let kind = (code - shift - first) % group;
    Some((char::from_u32(code - kind)?, kind as u8))
}

/// 读成清音的假名，候选里的浊音和半浊音读法各排在第几个。概率不够的不算。
fn rivals(glyph: &Glyph, symbol: &impl Fn(u16) -> String) -> Option<[Option<usize>; 2]> {
    let (plain, 0) = voicing(&symbol(glyph.options[0].0))? else {
        return None;
    };
    let mut found = [None; 2];
    for (i, option) in glyph.options.iter().enumerate().skip(1) {
        if option.1 < FLOOR {
            continue;
        }
        if let Some((_, kind @ 1..)) = voicing(&symbol(option.0)).filter(|v| v.0 == plain) {
            let slot = &mut found[usize::from(kind) - 1];
            *slot = slot.or(Some(i));
        }
    }
    found.iter().any(Option::is_some).then_some(found)
}

/// 某一档亮度上独立成块的一小片。
struct Spot {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    area: usize,
    /// 被它围在中间的空处有多少像素。
    hole: usize,
}

impl Spot {
    /// 半浊点那样大小的一团：长宽相近，比浊点的一个点大。
    fn round(&self, em: f32) -> bool {
        let fits = |v: f32| (0.2 * em..=0.42 * em).contains(&v);
        fits(self.width)
            && fits(self.height)
            && self.width <= 1.4 * self.height
            && self.height <= 1.4 * self.width
    }

    fn covers(&self, other: &Spot) -> bool {
        (self.x - other.x).abs() <= self.width / 2.0 + 1.0
            && (self.y - other.y).abs() <= self.height / 2.0 + 1.0
    }
}

/// 一处像浊点（两个并排的小点）或半浊点（一个小圈）的地方。
struct Mark<'a> {
    ring: bool,
    x: f32,
    parts: Vec<&'a Spot>,
}

fn spread(cells: &[bool], w: usize, h: usize, reach: usize) -> Vec<bool> {
    let mut across = vec![false; cells.len()];
    for y in 0..h {
        let row = &cells[y * w..][..w];
        for x in 0..w {
            across[y * w + x] =
                row[x.saturating_sub(reach)..(x + reach + 1).min(w)].contains(&true);
        }
    }
    let mut result = vec![false; cells.len()];
    for y in 0..h {
        for x in 0..w {
            result[y * w + x] =
                (y.saturating_sub(reach)..(y + reach + 1).min(h)).any(|y| across[y * w + x]);
        }
    }
    result
}

fn median(picture: &[u8], wanted: impl Fn(usize) -> bool) -> Option<f32> {
    let mut counts = [0usize; 256];
    let mut total = 0;
    for (i, &v) in picture.iter().enumerate() {
        if wanted(i) {
            counts[usize::from(v)] += 1;
            total += 1;
        }
    }
    let mut seen = 0;
    let middle = counts.iter().position(|&n| {
        seen += n;
        total > 0 && seen * 2 >= total
    })?;
    Some(middle as f32)
}

/// 字色和描边的亮度：笔画上的中位数，以及紧贴笔画外面一圈的中位数。
fn levels(picture: &GrayImage, strokes: &[bool], w: usize, h: usize) -> Option<(f32, f32)> {
    if strokes.iter().filter(|&&s| s).count() < 20 {
        return None;
    }
    let (near, far) = (spread(strokes, w, h, 1), spread(strokes, w, h, 3));
    let raw = picture.as_raw();
    let tone = median(raw, |i| strokes[i])?;
    let rim = median(raw, |i| far[i] && !near[i])?;
    ((tone - rim).abs() >= CONTRAST).then_some((tone, rim))
}

/// 这一行多数字的高度和上沿。画面杂物会把个别字的外框撑大，所以取中位数。
fn frame(bounds: &[Option<[usize; 4]>]) -> Option<(f32, f32)> {
    let mut heights: Vec<usize> = bounds.iter().flatten().map(|b| b[3] - b[1]).collect();
    heights.sort_unstable();
    let height = *heights.get(heights.len() / 2)?;
    let mut tops: Vec<usize> = bounds
        .iter()
        .flatten()
        .filter(|b| (b[3] - b[1]).abs_diff(height) * 4 <= height)
        .map(|b| b[1])
        .collect();
    tops.sort_unstable();
    Some((height as f32, *tops.get(tops.len() / 2)? as f32))
}

/// rows 这几行里，亮度过了 level 又独立成块的小片。比 limit 大的、碰到边界的不算。
fn spots(
    picture: &GrayImage,
    level: f32,
    bright: bool,
    rows: Range<usize>,
    limit: f32,
) -> Vec<Spot> {
    let w = picture.width() as usize;
    let h = rows.len();
    let lit: Vec<bool> = picture.as_raw()[rows.start * w..rows.end * w]
        .iter()
        .map(|&v| {
            if bright {
                f32::from(v) >= level
            } else {
                f32::from(v) <= level
            }
        })
        .collect();
    let mut seen = vec![false; lit.len()];
    let mut result = Vec::new();
    let mut stack = Vec::new();
    let mut cells = Vec::new();
    for start in 0..lit.len() {
        if !lit[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        cells.clear();
        while let Some(i) = stack.pop() {
            cells.push(i);
            let (x, y) = (i % w, i / w);
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    let n = ny * w + nx;
                    if lit[n] && !seen[n] {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        let (mut left, mut right, mut top, mut bottom) = (w, 0, h, 0);
        let (mut across, mut down) = (0, 0);
        for i in &cells {
            let (x, y) = (i % w, i / w);
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
            (across, down) = (across + x, down + y);
        }
        let (width, height) = (right - left + 1, bottom - top + 1);
        if width as f32 > limit || height as f32 > limit || cells.len() < 3 {
            continue;
        }
        if top == 0 || bottom == h - 1 || left == 0 || right == w - 1 {
            continue;
        }
        let area = cells.len();
        result.push(Spot {
            x: across as f32 / area as f32,
            y: rows.start as f32 + down as f32 / area as f32,
            width: width as f32,
            height: height as f32,
            area,
            hole: hole(&cells, w, [left, top, width, height]),
        });
    }
    result
}

/// 这一小片围在中间的空处有多少像素。
fn hole(cells: &[usize], stride: usize, [left, top, width, height]: [usize; 4]) -> usize {
    let (w, h) = (width + 2, height + 2);
    let mut open = vec![true; w * h];
    for i in cells {
        open[(i / stride - top + 1) * w + i % stride - left + 1] = false;
    }
    // 外面留了一圈空，从一个角出发就能走遍没有被围住的地方。
    // 小片按八个方向相连，空处就只能按上下左右走，否则会从两个斜着相接的像素之间钻进去。
    let mut stack = vec![0];
    open[0] = false;
    while let Some(i) = stack.pop() {
        let (x, y) = (i % w, i / w);
        // 减到零以下会绕成一个很大的数，和越过右边、下边一样被挡在外面。
        let beside = [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ];
        for (nx, ny) in beside {
            if nx < w && ny < h && open[ny * w + nx] {
                open[ny * w + nx] = false;
                stack.push(ny * w + nx);
            }
        }
    }
    open.iter().filter(|&&o| o).count()
}

/// 各档亮度找出的小片里，哪些像浊点或半浊点。
fn marks(levels: &[Vec<Spot>], em: f32) -> Vec<Mark<'_>> {
    let bodies: Vec<&Spot> = levels.iter().flatten().filter(|s| s.round(em)).collect();
    let mut result: Vec<Mark> = bodies
        .iter()
        .filter(|s| s.hole as f32 >= HOLE * s.width * s.height)
        .map(|&s| Mark {
            ring: true,
            x: s.x,
            parts: vec![s],
        })
        .collect();
    for level in levels {
        // 亮度切得高了小圈会断成两截，切得低了两个点会连成一团，这些都不能再当成两个点。
        let small: Vec<&Spot> = level
            .iter()
            .filter(|s| s.width.max(s.height) <= 0.24 * em && s.area as f32 >= DOT * em * em)
            .filter(|s| !bodies.iter().any(|b| b.covers(s)))
            .collect();
        for (n, &a) in small.iter().enumerate() {
            for &b in &small[n + 1..] {
                let apart = (a.x - b.x).abs();
                let aligned = (a.y - b.y).abs() <= 0.09 * em;
                if (0.1 * em..=0.32 * em).contains(&apart)
                    && aligned
                    && a.area.max(b.area) <= 3 * a.area.min(b.area)
                {
                    result.push(Mark {
                        ring: false,
                        x: (a.x + b.x) / 2.0,
                        parts: vec![a, b],
                    });
                }
            }
        }
    }
    result
}

/// 记号的每一部分在另一张图的同一个位置也是独立的小片。
/// 合成图里背景的线条会围出假的小点，单帧里没有。
fn confirmed(mark: &Mark, other: &[Vec<Spot>], em: f32) -> bool {
    let slack = 0.08 * em + 1.0;
    mark.parts.iter().all(|a| {
        other.iter().flatten().any(|b| {
            (a.x - b.x).abs() <= slack.max(a.width / 2.0)
                && (a.y - b.y).abs() <= slack.max(a.height / 2.0)
        })
    })
}

/// 横坐标 x 处的记号属于哪个字。浊点在字的右上方，不会越过到下一个字的六成。
fn owner(glyphs: &[Glyph], x: f32, em: f32) -> Option<usize> {
    (0..glyphs.len()).rev().find(|&k| {
        let from = x - glyphs[k].at;
        let room = glyphs.get(k + 1).map(|next| next.at - glyphs[k].at);
        (-0.15 * em..=0.7 * em).contains(&from) && room.is_none_or(|room| from <= 0.6 * room)
    })
}

#[derive(Clone, Copy, Default)]
struct Seen {
    pair: bool,
    ring: bool,
}

/// 每个字旁边看到了什么记号。字太小、分不出字色和描边、两张图是同一帧时返回 None。
fn look(
    glyphs: &[Glyph],
    fused: &GrayImage,
    single: &GrayImage,
    ink: &GrayImage,
) -> Option<Vec<Seen>> {
    let (w, h) = (ink.width() as usize, ink.height() as usize);
    if fused.dimensions() != ink.dimensions() || single.dimensions() != ink.dimensions() {
        return None;
    }
    // 字幕刚出现、还没来得及合成时两张图是同一帧，互相印证不了。
    if fused.as_raw() == single.as_raw() {
        return None;
    }
    let (em, top) = frame(&boxes(glyphs, ink))?;
    if em < LEGIBLE {
        return None;
    }
    let strokes: Vec<bool> = ink.as_raw().iter().map(|&p| p == 0).collect();
    // 浊点在字的上半部分，个别字（如「で」）在中间偏右。
    let rows = ((top - 0.2 * em).max(0.0) as usize).saturating_sub(2)
        ..((top + 0.65 * em) as usize + 3).min(h);
    let cut = |picture: &GrayImage| {
        let (tone, rim) = levels(picture, &strokes, w, h)?;
        let each = |part: &f32| {
            let level = rim + part * (tone - rim);
            spots(picture, level, tone > rim, rows.clone(), 0.45 * em)
        };
        Some(CUTS.iter().map(each).collect::<Vec<_>>())
    };
    let pictures = [cut(fused)?, cut(single)?];
    let mut seen = vec![Seen::default(); glyphs.len()];
    for (mine, other) in [(0, 1), (1, 0)] {
        for mark in marks(&pictures[mine], em) {
            if !confirmed(&mark, &pictures[other], em) {
                continue;
            }
            if let Some(k) = owner(glyphs, mark.x, em) {
                seen[k].ring |= mark.ring;
                seen[k].pair |= !mark.ring;
            }
        }
    }
    Some(seen)
}

/// 读成清音的假名，两张图上它的右上方都有浊点或半浊点、模型也给出了那种读法时，改用那种读法。
/// fused、single、ink 是同一行的合成图、单帧和笔画图，尺寸相同。
pub(super) fn settle(
    text: &mut Text,
    fused: &GrayImage,
    single: &GrayImage,
    ink: &GrayImage,
    symbol: impl Fn(u16) -> String,
) {
    // 大多数行没有拿不准清浊的假名，不必看图。
    let offers: Vec<_> = text.glyphs.iter().map(|g| rivals(g, &symbol)).collect();
    if offers.iter().all(Option::is_none) {
        return;
    }
    let Some(seen) = look(&text.glyphs, fused, single, ink) else {
        return;
    };
    for ((glyph, offer), seen) in text.glyphs.iter_mut().zip(offers).zip(seen) {
        let Some([voiced, half]) = offer else {
            continue;
        };
        // 看到小圈时不再理会两点：小圈断开的两截也像两个点。
        let chosen = if seen.ring {
            half
        } else if seen.pair {
            voiced
        } else {
            None
        };
        let Some(i) = chosen else {
            continue;
        };
        // 只对调两种读法的位置，把握照旧：清音仍然留在候选里，后面的核对还能把它换回来。
        let plain = glyph.options[0].0;
        glyph.options[0].0 = glyph.options[i].0;
        glyph.options[i].0 = plain;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    const KA: u16 = 1;
    const GA: u16 = 2;
    const HI: u16 = 3;
    const BI: u16 = 4;
    const PI: u16 = 5;
    const RA: u16 = 6;

    fn symbol(class: u16) -> String {
        ["", "か", "が", "ヒ", "ビ", "ピ", "ら"][usize::from(class)].to_owned()
    }

    /// 深色背景上带灰色描边的白字。每个字是 24×30 的方块，字距 40，上沿在第 16 行。
    struct Scene {
        fused: GrayImage,
        single: GrayImage,
        ink: GrayImage,
    }

    impl Scene {
        fn new(letters: u32) -> Self {
            let (w, h) = (40 * letters + 20, 56);
            let mut scene = Self {
                fused: GrayImage::from_pixel(w, h, Luma([40])),
                single: GrayImage::from_pixel(w, h, Luma([48])),
                ink: GrayImage::from_pixel(w, h, Luma([255])),
            };
            for n in 0..letters {
                scene.block(n * 40 + 10, 16, 24, 30, true);
            }
            scene
        }

        /// 一块带三像素描边的字色。strokes 表示笔画图里也有它。
        fn block(&mut self, x: u32, y: u32, w: u32, h: u32, strokes: bool) {
            for picture in [&mut self.fused, &mut self.single] {
                for py in y - 3..y + h + 3 {
                    for px in x - 3..x + w + 3 {
                        let inside = (x..x + w).contains(&px) && (y..y + h).contains(&py);
                        if inside {
                            picture.put_pixel(px, py, Luma([250]));
                        } else if picture.get_pixel(px, py).0[0] != 250 {
                            picture.put_pixel(px, py, Luma([120]));
                        }
                    }
                }
            }
            if strokes {
                for py in y..y + h {
                    for px in x..x + w {
                        self.ink.put_pixel(px, py, Luma([0]));
                    }
                }
            }
        }

        /// 从 x 开始的两个并排的点，各 w×h。
        fn dots(&mut self, x: u32, w: u32, h: u32) {
            self.block(x, 18, w, h, false);
            self.block(x + 6, 18, w, h, false);
        }

        /// 第一个字右上角 10×10 的一团，四周留 wall 像素，中间挖空。
        fn ring(&mut self, wall: u32) {
            self.block(37, 13, 10, 10, false);
            for picture in [&mut self.fused, &mut self.single] {
                for py in 13 + wall..23 - wall {
                    for px in 37 + wall..47 - wall {
                        picture.put_pixel(px, py, Luma([120]));
                    }
                }
            }
        }

        fn read(&self, letters: &[&[(u16, f32)]]) -> String {
            let glyphs = letters
                .iter()
                .zip(0u16..)
                .map(|(options, n)| Glyph {
                    options: options.to_vec(),
                    at: f32::from(n) * 40.0 + 22.0,
                })
                .collect();
            let mut text = Text { glyphs };
            settle(&mut text, &self.fused, &self.single, &self.ink, symbol);
            text.classes().into_iter().map(symbol).collect()
        }
    }

    const KA_OR_GA: &[(u16, f32)] = &[(KA, 0.8), (GA, 0.15)];
    const HI_OR_PI: &[(u16, f32)] = &[(HI, 0.6), (BI, 0.2), (PI, 0.15)];
    const RA_ONLY: &[(u16, f32)] = &[(RA, 0.99)];

    #[test]
    fn kana_forms_are_grouped_with_their_plain_form() {
        assert_eq!(voicing("か"), Some(('か', 0)));
        assert_eq!(voicing("が"), Some(('か', 1)));
        assert_eq!(voicing("ぢ"), Some(('ち', 1)));
        assert_eq!(voicing("づ"), Some(('つ', 1)));
        assert_eq!(voicing("で"), Some(('て', 1)));
        assert_eq!(voicing("ど"), Some(('と', 1)));
        assert_eq!(voicing("ば"), Some(('は', 1)));
        assert_eq!(voicing("ぱ"), Some(('は', 2)));
        assert_eq!(voicing("ぽ"), Some(('ほ', 2)));
        assert_eq!(voicing("ビ"), Some(('ヒ', 1)));
        assert_eq!(voicing("ピ"), Some(('ヒ', 2)));
        assert_eq!(voicing("ド"), Some(('ト', 1)));
        assert_eq!(voicing("ウ"), Some(('ウ', 0)));
        assert_eq!(voicing("ヴ"), Some(('ウ', 1)));
        assert_eq!(voicing("ゔ"), Some(('う', 1)));
        for other in [
            "っ", "な", "の", "ま", "ッ", "ン", "ヷ", "E", "日", "がが", "",
        ] {
            assert_eq!(voicing(other), None, "{other}");
        }
    }

    #[test]
    fn two_dots_beside_a_letter_make_it_voiced() {
        let mut scene = Scene::new(2);
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "から");
        scene.dots(38, 3, 3);
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "がら");
        assert_eq!(scene.read(&[HI_OR_PI, RA_ONLY]), "ビら");
    }

    #[test]
    fn a_ring_beside_a_letter_makes_it_half_voiced() {
        let mut scene = Scene::new(2);
        scene.ring(3);
        assert_eq!(scene.read(&[HI_OR_PI, RA_ONLY]), "ピら");
        // か行没有半浊音，小圈不是这个字的一部分。
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "から");
    }

    #[test]
    fn a_ring_one_pixel_thick_still_has_a_hole() {
        // 缺了四个角的细圈，相邻的像素只在斜向相接。
        let cells: Vec<usize> = (0..49)
            .filter(|i| {
                let (x, y) = (i % 7, i / 7);
                let edge = |v: usize| v == 0 || v == 6;
                let corner = |v: usize| v <= 1 || v >= 5;
                let outline = edge(x) || edge(y);
                let diagonal = (x == 1 || x == 5) && (y == 1 || y == 5);
                (outline && !(corner(x) && corner(y))) || diagonal
            })
            .collect();
        assert_eq!(cells.len(), 16);
        assert_eq!(hole(&cells, 7, [0, 0, 7, 7]), 21);
    }

    #[test]
    fn a_blob_with_a_pinhole_is_neither_a_ring_nor_two_dots() {
        let mut scene = Scene::new(2);
        scene.ring(4);
        assert_eq!(scene.read(&[HI_OR_PI, RA_ONLY]), "ヒら");
    }

    #[test]
    fn a_reading_the_model_never_offered_is_not_invented() {
        let mut scene = Scene::new(2);
        scene.dots(38, 3, 3);
        assert_eq!(scene.read(&[&[(KA, 0.99), (GA, 0.005)], RA_ONLY]), "から");
        assert_eq!(scene.read(&[&[(KA, 0.9), (RA, 0.1)], RA_ONLY]), "から");
        // 只把清音改成浊音，读成浊音的字不动。
        assert_eq!(scene.read(&[&[(PI, 0.6), (BI, 0.4)], RA_ONLY]), "ピら");
    }

    #[test]
    fn specks_are_too_small_to_be_dots() {
        let mut scene = Scene::new(2);
        scene.dots(38, 1, 3);
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "から");
    }

    #[test]
    fn dots_seen_in_only_one_picture_do_not_count() {
        let mut scene = Scene::new(2);
        scene.dots(38, 3, 3);
        let mut other = Scene::new(2);
        scene.single = other.single.clone();
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "から");
        // 另一张图里只有其中一个点也不算。
        other.block(38, 18, 3, 3, false);
        scene.single = other.single;
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "から");
    }

    #[test]
    fn one_frame_shown_twice_is_not_a_second_opinion() {
        let mut scene = Scene::new(2);
        scene.dots(38, 3, 3);
        scene.single = scene.fused.clone();
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "から");
    }

    #[test]
    fn a_mark_most_of_the_way_to_the_next_letter_is_not_this_ones() {
        let glyph = |at| Glyph {
            options: vec![(KA, 1.0)],
            at,
        };
        let tight = [glyph(22.0), glyph(52.0)];
        assert_eq!(owner(&tight, 39.0, 30.0), Some(0));
        assert_eq!(owner(&tight, 42.0, 30.0), None);
        assert_eq!(owner(&tight[..1], 42.0, 30.0), Some(0));
    }

    #[test]
    fn dots_nearer_the_next_letter_do_not_belong_to_this_one() {
        let mut scene = Scene::new(2);
        scene.block(48, 10, 3, 3, false);
        scene.block(54, 10, 3, 3, false);
        assert_eq!(scene.read(&[KA_OR_GA, KA_OR_GA]), "かか");
    }

    #[test]
    fn the_chosen_form_keeps_the_models_confidence() {
        let mut scene = Scene::new(1);
        scene.dots(38, 3, 3);
        let mut text = Text {
            glyphs: vec![Glyph {
                options: vec![(KA, 0.6), (RA, 0.2), (GA, 0.15)],
                at: 22.0,
            }],
        };
        settle(&mut text, &scene.fused, &scene.single, &scene.ink, symbol);
        let options = &text.glyphs[0].options;
        assert_eq!(options[..], [(GA, 0.6), (RA, 0.2), (KA, 0.15)]);
    }

    #[test]
    fn dark_text_on_a_light_background_works_the_same() {
        let mut scene = Scene::new(2);
        scene.dots(38, 3, 3);
        for picture in [&mut scene.fused, &mut scene.single] {
            for v in picture.iter_mut() {
                *v = 255 - *v;
            }
        }
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "がら");
    }

    #[test]
    fn low_contrast_is_left_alone() {
        let mut scene = Scene::new(2);
        scene.dots(38, 3, 3);
        for picture in [&mut scene.fused, &mut scene.single] {
            for v in picture.iter_mut() {
                *v = 100 + *v / 10;
            }
        }
        assert_eq!(scene.read(&[KA_OR_GA, RA_ONLY]), "から");
    }
}
