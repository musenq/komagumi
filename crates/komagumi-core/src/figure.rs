//! 背景が透明な絵の、人物のある所を調べる。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use image::{DynamicImage, ImageDecoder, RgbaImage};

use crate::layout::Point;

/// これより濃い画素を、人物の一部とみなす（0〜255）。薄い汚れで、離れた2人がつながるのを防ぐ
const SOLID: u8 = 32;
/// 人物の縁の薄い画素を、どこまで離れたものまで残すか（px）
const FRINGE: i64 = 3;
/// 全体に対してこれより小さいかたまりは、ごみとみなす
const SPECK: f32 = 0.001;
/// 全体に対してこれより小さいかたまりは、選ぶ候補に出さない
const SMALL: f32 = 0.03;
/// 透明な所がこれより少ない絵は、切り抜いていないとみなす
const CLEAR: f32 = 0.02;
/// ある所を覚えておく升目の、長いほうの辺の数
const CELLS: f32 = 128.0;

/// 絵のうち、透明でない所
#[derive(Debug)]
pub struct Figure {
    /// 絵の寸法（px）
    pub size: Point,
    /// 人物を囲む範囲（px）[左, 上, 右, 下]
    pub rect: [f32; 4],
    /// 透明な所があるか
    pub clear: bool,
    /// つながったかたまり。左から順
    pub pieces: Vec<Piece>,
    /// 升目の1辺（px）と、横の数
    cell: f32,
    columns: usize,
    cells: Vec<bool>,
}

/// つながったかたまり1つ
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// かたまりの中の点（絵に対する割合）。`pick` にそのまま書ける
    pub at: Point,
    /// 囲む範囲（絵に対する割合）[左, 上, 右, 下]
    pub rect: [f32; 4],
}

impl Figure {
    /// 升目のうち、人物のある所の中心（絵に対する割合）
    pub fn cells(&self) -> impl Iterator<Item = Point> {
        let found = self.cells.iter().enumerate().filter(|c| *c.1).map(|c| c.0);
        found.map(|i| {
            let place = [i % self.columns, i / self.columns];
            [0, 1].map(|k| ((place[k] as f32 + 0.5) * self.cell / self.size[k]).min(1.0))
        })
    }

    /// 升目1つの大きさ（px）
    pub fn cell(&self) -> f32 {
        self.cell
    }

    /// 絵に対する割合の位置に、人物があるか
    pub fn covers(&self, ratio: Point) -> bool {
        if !ratio.iter().all(|v| (0.0..1.0).contains(v)) {
            return false;
        }
        let [x, y] = [0, 1].map(|i| (ratio[i] * self.size[i] / self.cell) as usize);
        self.cells.get(y * self.columns + x).copied().unwrap_or_default()
    }
}

/// 絵を読む。撮影の向きの情報があれば、回しておく
pub fn load(path: &Path) -> Result<RgbaImage, String> {
    let reader =
        image::ImageReader::open(path).and_then(image::ImageReader::with_guessed_format).map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    image.apply_orientation(orientation);
    Ok(image.into_rgba8())
}

type Key = (PathBuf, u64, Option<SystemTime>, Option<[u32; 2]>);

/// 絵を調べる。`pick` を渡すと、そこにつながった所だけを人物とみなす
///
/// 画面で動かしている間は何度も呼ぶので、同じファイルの結果を覚えておく
pub fn read(path: &Path, pick: Option<Point>) -> Result<Arc<Figure>, String> {
    /// 覚えておく数。1つは数KBなので、あふれたら全部捨てる
    const KEPT: usize = 64;
    static KNOWN: Mutex<Option<HashMap<Key, Arc<Figure>>>> = Mutex::new(None);
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let key = (path.to_owned(), meta.len(), meta.modified().ok(), pick.map(|p| p.map(f32::to_bits)));
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = known().as_ref().and_then(|k| k.get(&key)) {
        return Ok(found.clone());
    }
    let figure = Arc::new(examine(&load(path)?, pick)?);
    let mut known = known();
    let known = known.get_or_insert_default();
    if known.len() >= KEPT {
        known.clear();
    }
    known.insert(key, figure.clone());
    Ok(figure)
}

/// `pick` につながった所だけを残し、ほかを透明にする
pub fn isolate(image: &mut RgbaImage, pick: Point) {
    let regions = Regions::new(image);
    let Some(chosen) = regions.nearest(image, pick) else { return };
    let (w, h) = (i64::from(image.width()), i64::from(image.height()));
    let near = |x: i64, y: i64| {
        let mut around = (-FRINGE..=FRINGE).flat_map(|dy| (-FRINGE..=FRINGE).map(move |dx| (x + dx, y + dy)));
        around
            .any(|(x, y)| (0..w).contains(&x) && (0..h).contains(&y) && regions.labels[(y * w + x) as usize] == chosen)
    };
    for (i, pixel) in image.pixels_mut().enumerate() {
        let label = regions.labels[i];
        let keep = match label {
            0 => pixel[3] > 0 && near(i as i64 % w, i as i64 / w),
            label => label == chosen,
        };
        if !keep {
            pixel.0 = [0; 4];
        }
    }
}

fn examine(image: &RgbaImage, pick: Option<Point>) -> Result<Figure, String> {
    let (w, h) = image.dimensions();
    let size = [w as f32, h as f32];
    let regions = Regions::new(image);
    let solid: usize = regions.found.iter().map(|r| r.count).sum();
    if solid == 0 {
        return Err(tr!("画像全体が透明です", "Image is completely transparent").into());
    }
    let chosen = pick.and_then(|p| regions.nearest(image, p));
    let shown = |label: u32| match chosen {
        Some(chosen) => label == chosen,
        None => label > 0 && regions.found[label as usize - 1].count as f32 >= solid as f32 * SPECK,
    };
    let mut rect = [f32::MAX, f32::MAX, 0.0, 0.0];
    for (_, r) in regions.found.iter().enumerate().filter(|(i, _)| shown(*i as u32 + 1)) {
        let [l, t, right, b] = r.rect.map(|v| v as f32);
        rect = [rect[0].min(l), rect[1].min(t), rect[2].max(right + 1.0), rect[3].max(b + 1.0)];
    }

    let cell = (size[0].max(size[1]) / CELLS).max(1.0);
    let columns = (size[0] / cell).ceil() as usize;
    let mut counts = vec![[0u32; 2]; columns * (size[1] / cell).ceil() as usize];
    for (i, label) in regions.labels.iter().enumerate() {
        let (x, y) = (i % w as usize, i / w as usize);
        let at = (y as f32 / cell) as usize * columns + (x as f32 / cell) as usize;
        counts[at][0] += u32::from(shown(*label));
        counts[at][1] += 1;
    }
    let cells = counts.iter().map(|[on, all]| on * 2 > *all).collect();

    let middles = regions.middles(image);
    let mut pieces: Vec<_> = regions
        .found
        .iter()
        .zip(middles)
        .filter(|(r, _)| r.count as f32 >= solid as f32 * SMALL)
        .map(|(r, at)| {
            let [l, t, right, b] = r.rect.map(|v| v as f32);
            Piece { at, rect: [l / size[0], t / size[1], (right + 1.0) / size[0], (b + 1.0) / size[1]] }
        })
        .collect();
    pieces.sort_by(|a, b| (a.rect[0] + a.rect[2]).total_cmp(&(b.rect[0] + b.rect[2])));
    let clear = regions.labels.len() - solid;
    let clear = clear as f32 >= regions.labels.len() as f32 * CLEAR;
    Ok(Figure { size, rect, clear, pieces, cell, columns, cells })
}

/// つながったかたまりに、1から番号を付けたもの
struct Regions {
    /// 画素ごとの番号。0は透明
    labels: Vec<u32>,
    found: Vec<Region>,
}

struct Region {
    count: usize,
    /// 端の画素 [左, 上, 右, 下]
    rect: [u32; 4],
    /// 位置の合計
    sum: [f64; 2],
}

impl Regions {
    fn new(image: &RgbaImage) -> Self {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let solid: Vec<bool> = image.pixels().map(|p| p[3] >= SOLID).collect();
        let mut labels = vec![0; solid.len()];
        let (mut found, mut waiting) = (Vec::new(), Vec::new());
        for start in 0..solid.len() {
            if !solid[start] || labels[start] != 0 {
                continue;
            }
            let label = found.len() as u32 + 1;
            let mut region = Region { count: 0, rect: [u32::MAX, u32::MAX, 0, 0], sum: [0.0; 2] };
            labels[start] = label;
            waiting.push(start);
            while let Some(i) = waiting.pop() {
                let (x, y) = (i % w, i / w);
                let [l, t, r, b] = region.rect;
                let (px, py) = (x as u32, y as u32);
                region.rect = [l.min(px), t.min(py), r.max(px), b.max(py)];
                region.count += 1;
                region.sum = [region.sum[0] + x as f64, region.sum[1] + y as f64];
                for ny in y.saturating_sub(1)..(y + 2).min(h) {
                    for nx in x.saturating_sub(1)..(x + 2).min(w) {
                        let n = ny * w + nx;
                        if solid[n] && labels[n] == 0 {
                            labels[n] = label;
                            waiting.push(n);
                        }
                    }
                }
            }
            found.push(region);
        }
        Self { labels, found }
    }

    /// `at`（絵に対する割合）に一番近いかたまりの番号
    fn nearest(&self, image: &RgbaImage, at: Point) -> Option<u32> {
        let (w, h) = image.dimensions();
        let [x, y] = [at[0] * w as f32, at[1] * h as f32];
        let inside = (y.max(0.0) as u32).min(h - 1) as usize * w as usize + (x.max(0.0) as u32).min(w - 1) as usize;
        if self.labels[inside] > 0 {
            return Some(self.labels[inside]);
        }
        let far = |i: usize| ((i % w as usize) as f32 - x).hypot((i / w as usize) as f32 - y);
        let solid = self.labels.iter().enumerate().filter(|(_, label)| **label > 0);
        solid.min_by(|a, b| far(a.0).total_cmp(&far(b.0))).map(|(_, label)| *label)
    }

    /// かたまりごとの、重心に一番近い画素の位置（絵に対する割合）
    fn middles(&self, image: &RgbaImage) -> Vec<Point> {
        let (w, h) = image.dimensions();
        let centers: Vec<_> = self.found.iter().map(|r| r.sum.map(|s| (s / r.count as f64) as f32)).collect();
        let mut best = vec![(f32::MAX, [0.0, 0.0]); centers.len()];
        for (i, label) in self.labels.iter().enumerate().filter(|(_, label)| **label > 0) {
            let (x, y) = ((i % w as usize) as f32, (i / w as usize) as f32);
            let k = *label as usize - 1;
            let far = (x - centers[k][0]).hypot(y - centers[k][1]);
            if far < best[k].0 {
                best[k] = (far, [(x + 0.5) / w as f32, (y + 0.5) / h as f32]);
            }
        }
        best.into_iter().map(|b| b.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    /// 外枠の重なる、離れた2つのかたまりと、小さなごみ
    fn two() -> RgbaImage {
        RgbaImage::from_fn(200, 100, |x, y| {
            let left =
                (10..80).contains(&x) && (10..90).contains(&y) || (80..110).contains(&x) && (10..20).contains(&y);
            let right = (95..180).contains(&x) && (40..95).contains(&y);
            let speck = x == 199 && y == 0;
            // 片方のまわりにだけ、薄い縁がある
            let fringe = (92..95).contains(&x) && (40..95).contains(&y);
            Rgba(match (left || right || speck, fringe) {
                (true, _) => [200, 10, 10, 255],
                (_, true) => [200, 10, 10, 20],
                _ => [90, 90, 90, 0],
            })
        })
    }

    #[test]
    fn one_of_two_people_can_be_picked() {
        let all = examine(&two(), None).unwrap();
        assert!(all.clear);
        assert_eq!(all.rect, [10.0, 10.0, 180.0, 95.0], "ごみは数えない");
        assert_eq!(all.pieces.len(), 2);
        let [left, right] = &all.pieces[..] else { unreachable!() };
        assert!(left.rect[2] > right.rect[0], "外枠は重なっている");

        let one = examine(&two(), Some(right.at)).unwrap();
        assert_eq!(one.rect, [95.0, 40.0, 180.0, 95.0]);
        assert!(one.covers([0.7, 0.7]) && !one.covers([0.2, 0.5]) && !one.covers([1.2, 0.5]));
        assert!(all.covers([0.2, 0.5]));
        assert!(one.cells().all(|p| p[0] > 0.45) && one.cells().count() > 100);

        let mut image = two();
        isolate(&mut image, right.at);
        assert_eq!(image.get_pixel(50, 50).0, [0; 4]);
        assert_eq!(image.get_pixel(100, 15).0, [0; 4]);
        assert_eq!(image.get_pixel(120, 60).0, [200, 10, 10, 255]);
        assert_eq!(image.get_pixel(93, 60)[3], 20, "縁のなめらかさは残す");
        // 何もない所を指したら、一番近いかたまりにする
        let mut image = two();
        isolate(&mut image, [0.95, 0.8]);
        assert_eq!((image.get_pixel(50, 50)[3], image.get_pixel(120, 60)[3]), (0, 255));
    }

    #[test]
    fn plain_pictures_are_told_apart() {
        let filled = RgbaImage::from_pixel(40, 30, Rgba([1, 2, 3, 255]));
        let found = examine(&filled, None).unwrap();
        assert!(!found.clear && found.rect == [0.0, 0.0, 40.0, 30.0]);
        assert!(examine(&RgbaImage::new(40, 30), None).is_err());
    }
}
