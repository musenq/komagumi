//! 何ページかを見開きの形に並べる。ページをまたいだ流れを、1枚の画像で確かめるため。

use crate::Result;
use crate::diagnostic::Diagnostic;
use crate::font::Fonts;
use crate::layout::Point;
use crate::manuscript::{Direction, Side};
use crate::overlay::{rectangle, tag};
use crate::scene::{Color, Item, Part, Scene};

/// 見開きと見開きの間（mm）
const GAP: f32 = 16.0;
/// 見開きの、2ページの間
const FOLD: f32 = 1.0;
/// ページの下の、番号を書く所の高さ
const LABEL: f32 = 18.0;
const LABEL_SIZE: f32 = 10.0;
const BACKGROUND: Color = Color::gray(190);

/// 並べた結果。ページの絵は、描く側が `pages` の位置に置く
pub struct Overview {
    /// ページ番号と左上の位置（mm）。番号の順
    pub pages: Vec<(u32, Point)>,
    /// 背景とページ番号
    pub scene: Scene,
}

/// `pages` を並べる。1ページ目を `first` の側に置き、向かい合うページを隣に並べる。選ばれなかった相手の所は空ける
pub fn overview(pages: &[u32], page: [f32; 2], direction: Direction, first: Side) -> Result<Overview> {
    // 1ページ目が、先に読む側にあれば1と2、あとに読む側なら2と3が向かい合う
    let paired = first == if direction == Direction::Rtl { Side::Right } else { Side::Left };
    let spread = |n: u32| (n + u32::from(paired)) / 2;
    let mut pages = pages.to_vec();
    pages.sort_unstable();
    pages.dedup();
    let mut spreads: Vec<u32> = pages.iter().map(|n| spread(*n)).collect();
    spreads.dedup();

    let cell = [page[0] * 2.0 + FOLD, page[1] + LABEL];
    let total = |columns: usize| {
        let rows = spreads.len().div_ceil(columns);
        [columns as f32 * (cell[0] + GAP) + GAP, rows as f32 * (cell[1] + GAP) + GAP]
    };
    // 同じ大きさの画像の中で、ページが一番大きく写る並べ方にする
    let long = |columns: &usize| total(*columns).into_iter().fold(0.0, f32::max);
    let columns = (1..=spreads.len()).min_by(|a, b| long(a).total_cmp(&long(b))).unwrap_or(1);
    let size = total(columns);

    // 読む向きに数えて何番目か、を左からの位置に直す
    let from_left = |i: usize, count: usize| if direction == Direction::Rtl { count - 1 - i } else { i } as f32;
    let second = if direction == Direction::Rtl { Side::Left } else { Side::Right };
    let place = |n: u32| {
        let i = spreads.iter().position(|s| *s == spread(n)).unwrap_or_default();
        let x = GAP + from_left(i % columns, columns) * (cell[0] + GAP);
        let half = from_left(usize::from(first.of(n) == second), 2) * (page[0] + FOLD);
        [x + half, GAP + (i / columns) as f32 * (cell[1] + GAP)]
    };
    let pages: Vec<_> = pages.into_iter().map(|n| (n, place(n))).collect();

    let mut fonts = Fonts::default();
    let index = fonts.load("gothic", std::path::Path::new(""))?;
    let background = rectangle([0.0, 0.0, size[0], size[1]]);
    let mut items = vec![Item::plain(Part::Guide, vec![background], BACKGROUND)];
    for (n, [x, y]) in &pages {
        let center = [x + page[0] / 2.0, y + page[1] + LABEL / 2.0];
        tag(&mut items, &fonts.list[index], index, &n.to_string(), LABEL_SIZE, center, size);
    }
    let diagnostics = Vec::<Diagnostic>::new();
    let scene = Scene {
        size,
        bleed: 0.0,
        edges: [0.0; 4],
        background: Color::WHITE,
        items,
        fonts,
        diagnostics,
        for_print: vec![],
    };
    Ok(Overview { pages, scene })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(pages: &[u32], direction: Direction) -> Vec<(u32, Point)> {
        let first = if direction == Direction::Rtl { Side::Left } else { Side::Right };
        overview(pages, [100.0, 150.0], direction, first).unwrap().pages
    }

    #[test]
    fn facing_pages_are_side_by_side_in_reading_order() {
        let all = places(&[1, 2, 3, 4, 5], Direction::Rtl);
        let [p1, p2, p3, p4, p5] = [0, 1, 2, 3, 4].map(|i| all[i].1);
        assert!(p2[0] == p3[0] + 100.0 + FOLD && p2[1] == p3[1], "2が右、3が左");
        assert!(p4[0] == p5[0] + 100.0 + FOLD && p4[1] == p5[1]);
        assert!(p1[0] > p2[0] && p1[1] == p2[1], "右から読み始める");

        let ltr = places(&[2, 3], Direction::Ltr);
        assert!(ltr[0].1[0] < ltr[1].1[0], "左から読む作品では、2が左");
    }

    #[test]
    fn the_first_two_pages_can_face_each_other() {
        for (direction, first) in [(Direction::Rtl, Side::Right), (Direction::Ltr, Side::Left)] {
            let all = overview(&[1, 2, 3, 4], [100.0, 150.0], direction, first).unwrap().pages;
            let step = if direction == Direction::Rtl { -100.0 - FOLD } else { 100.0 + FOLD };
            for pair in all.chunks(2) {
                assert!((pair[1].1[0] - pair[0].1[0] - step).abs() < 0.01 && pair[0].1[1] == pair[1].1[1], "{pair:?}");
            }
        }
    }

    #[test]
    fn pages_do_not_overlap_and_stay_inside() {
        for count in 1..=40 {
            let pages: Vec<u32> = (1..=count).rev().chain([1]).collect();
            let o = overview(&pages, [182.0, 257.0], Direction::Rtl, Side::Left).unwrap();
            assert_eq!(o.pages.len(), count as usize);
            for (i, (n, a)) in o.pages.iter().enumerate() {
                assert_eq!(*n, i as u32 + 1);
                assert!(a[0] > 0.0 && a[1] > 0.0, "{n}");
                assert!(a[0] + 182.0 < o.scene.size[0] && a[1] + 257.0 + LABEL < o.scene.size[1], "{n}");
                assert!(
                    o.pages[..i].iter().all(|(_, b)| (a[0] - b[0]).abs() > 182.0 || (a[1] - b[1]).abs() > 257.0),
                    "{n}"
                );
            }
        }
    }
}
