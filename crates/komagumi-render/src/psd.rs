//! シーンを、レイヤーを分けたPSDにする。ほかのお絵描きソフトで仕上げの加筆をするときに使う。
//!
//! 文字も絵として入れる。下から、紙、コマの絵、枠線、飛び出す絵、フキダシと文字、ページ番号の順に重ねると、PNGと同じ見た目になる。

use komagumi_core::{tr, trf};
use std::ops::Range;

use komagumi_core::Scene;
use komagumi_core::scene::{Color, Item, Part};
use tiny_skia::Pixmap;

use crate::tone::Tone;
use crate::{Area, Error, Options, Rendered, Source, draw_items, render, sheet};

/// PSDに書ける、1辺の長さの上限（px）
const LONGEST: u32 = 30_000;

/// 重ねるもの。下から順
enum Layer {
    /// レイヤーをまとめるフォルダの、下の端と上の端
    Bottom,
    Top(&'static str),
    Picture(Picture),
}

struct Picture {
    name: String,
    /// 紙の上の範囲（px） [左, 上, 右, 下]
    rect: [u32; 4],
    /// 透明度、赤、緑、青。圧縮してある
    channels: [Vec<u8>; 4],
}

/// 幅と高さ（px）と、ファイルの中身
pub fn encode(scene: &Scene, options: Options) -> Result<([u32; 2], Vec<u8>), Error> {
    let flat = render(scene, options)?;
    let size = [flat.width, flat.height];
    if size.iter().any(|v| *v > LONGEST) {
        return Err(Error::Psd(trf!(
            "1辺が{LONGEST}pxを超えます。dpiを下げてください",
            "One side is longer than {LONGEST} px. Lower dpi"
        )));
    }
    let layers = layers(scene, options)?;

    let mut out = Vec::new();
    out.extend(b"8BPS\0\x01\0\0\0\0\0\0");
    // チャンネルの数、高さ、幅、1色のビット数、RGB
    out.extend(3u16.to_be_bytes());
    out.extend(size[1].to_be_bytes());
    out.extend(size[0].to_be_bytes());
    out.extend(8u16.to_be_bytes());
    out.extend(3u16.to_be_bytes());
    // 色の表はない
    long(&mut out, 0)?;
    block(&mut out, |out| resources(out, scene, options))?;
    block(&mut out, |out| {
        block(out, |out| {
            layer_info(out, &layers)?;
            pad(out, 4);
            Ok(())
        })?;
        // 全体のマスクはない
        long(out, 0)
    })?;
    let channel = |i: usize| flat.rgb.iter().skip(i).step_by(3).copied().collect::<Vec<_>>();
    let (mut lengths, mut data) = (Vec::new(), Vec::new());
    for i in 0..3 {
        pack(&channel(i), size[0], &mut lengths, &mut data);
    }
    out.extend(1u16.to_be_bytes());
    out.extend(lengths);
    out.extend(data);
    Ok((size, out))
}

/// 1枚にまとめたPSD。カラーの本では色のないページもRGBにして、全部のページをそろえる
pub fn flat(image: &Rendered, scene: &Scene, options: Options, tone: Tone) -> Result<Vec<u8>, Error> {
    let size = [image.width, image.height];
    if size.iter().any(|v| *v > LONGEST) {
        return Err(Error::Psd(trf!(
            "1辺が{LONGEST}pxを超えます。dpiを下げてください",
            "One side is longer than {LONGEST} px. Lower dpi"
        )));
    }
    /// 色の種類を表す番号
    const BITMAP: u16 = 0;
    const GRAY: u16 = 1;
    const RGB: u16 = 3;
    let plane = |i: usize| image.rgb.iter().skip(i).step_by(3).copied().collect::<Vec<_>>();
    let (mode, depth, width, planes) = match tone {
        // PSDの2階調は、1が黒
        Tone::Bw => (BITMAP, 1u16, size[0].div_ceil(8), vec![image.bits().iter().map(|v| !v).collect()]),
        Tone::Gray => (GRAY, 8, size[0], vec![plane(0)]),
        Tone::Full => (RGB, 8, size[0], (0..3).map(plane).collect()),
    };
    let mut out = Vec::new();
    out.extend(b"8BPS\0\x01\0\0\0\0\0\0");
    out.extend((planes.len() as u16).to_be_bytes());
    out.extend(size[1].to_be_bytes());
    out.extend(size[0].to_be_bytes());
    out.extend(depth.to_be_bytes());
    out.extend(mode.to_be_bytes());
    // 色の表はない
    long(&mut out, 0)?;
    block(&mut out, |out| resources(out, scene, options))?;
    // レイヤーはない
    long(&mut out, 0)?;
    let (mut lengths, mut data) = (Vec::new(), Vec::new());
    planes.iter().for_each(|p| pack(p, width, &mut lengths, &mut data));
    out.extend(1u16.to_be_bytes());
    out.extend(lengths);
    out.extend(data);
    Ok(out)
}

/// 解像度と、仕上がりの位置を示すガイド
fn resources(out: &mut Vec<u8>, scene: &Scene, options: Options) -> Result<(), Error> {
    let mut resource = |id: u16, data: Vec<u8>| {
        out.extend(b"8BIM");
        out.extend(id.to_be_bytes());
        // 名前なし
        out.extend([0, 0]);
        long(out, data.len())?;
        out.extend(data);
        pad(out, 2);
        Ok::<_, Error>(())
    };
    let dpi = ((options.dpi * 65536.0) as u32).to_be_bytes();
    // 横と縦の解像度。1つ目の1はインチごと、2つ目の2はセンチ表示
    resource(1005, [&dpi[..], &[0, 1, 0, 2], &dpi, &[0, 1, 0, 2]].concat())?;
    if options.area == Area::Bleed && scene.bleed > 0.0 {
        let mut data = Vec::new();
        data.extend(1u32.to_be_bytes());
        data.extend([576u32.to_be_bytes(), 576u32.to_be_bytes()].concat());
        data.extend(4u32.to_be_bytes());
        for (length, from, direction) in [(scene.size[0], scene.edges[0], 0u8), (scene.size[1], scene.edges[1], 1)] {
            for at in [from, from + length] {
                // 1pxの32分の1の単位
                data.extend(((at * options.dpi / 25.4 * 32.0).round() as i32).to_be_bytes());
                data.push(direction);
            }
        }
        resource(1032, data)?;
    }
    Ok(())
}

fn layer_info(out: &mut Vec<u8>, layers: &[Layer]) -> Result<(), Error> {
    let count = i16::try_from(layers.len())
        .map_err(|_| Error::Psd(tr!("レイヤーが多すぎます", "There are too many layers").into()))?;
    out.extend(count.to_be_bytes());
    /// 中身のないチャンネル。圧縮なしの印だけを書く
    const EMPTY: [u8; 2] = [0, 0];
    for layer in layers {
        let (name, [left, top, right, bottom], lengths, kind) = match layer {
            Layer::Picture(p) => (p.name.as_str(), p.rect, p.channels.each_ref().map(Vec::len), None),
            Layer::Bottom => ("</Layer group>", [0; 4], [EMPTY.len(); 4], Some(3u32)),
            Layer::Top(name) => (*name, [0; 4], [EMPTY.len(); 4], Some(1)),
        };
        for v in [top, left, bottom, right] {
            out.extend(v.to_be_bytes());
        }
        out.extend(4u16.to_be_bytes());
        for (id, length) in [-1i16, 0, 1, 2].into_iter().zip(lengths) {
            out.extend(id.to_be_bytes());
            long(out, length)?;
        }
        // 重ね方は通常。フォルダの上の端だけは、中身をそのまま重ねる
        out.extend(b"8BIM");
        out.extend(if kind == Some(1) { b"pass" } else { b"norm" });
        // 不透明度、クリッピングなし、表示する、詰め物
        out.extend([255, 0, 0, 0]);
        block(out, |out| {
            // マスクと、色ごとの重ね方はない
            long(out, 0)?;
            long(out, 0)?;
            // 古い読み方のための名前は、英数字だけにする
            let plain: Vec<u8> = name.bytes().filter(u8::is_ascii_graphic).take(31).collect();
            let from = out.len();
            out.push(plain.len() as u8);
            out.extend(&plain);
            while !(out.len() - from).is_multiple_of(4) {
                out.push(0);
            }
            out.extend(b"8BIMluni");
            block(out, |out| {
                let units: Vec<u16> = name.encode_utf16().collect();
                long(out, units.len())?;
                units.iter().for_each(|u| out.extend(u.to_be_bytes()));
                if !units.len().is_multiple_of(2) {
                    out.extend([0, 0]);
                }
                Ok(())
            })?;
            if let Some(kind) = kind {
                out.extend(b"8BIMlsct");
                block(out, |out| {
                    out.extend(kind.to_be_bytes());
                    out.extend(if kind == 1 { b"8BIMpass" } else { b"8BIMnorm" });
                    Ok(())
                })?;
            }
            Ok(())
        })?;
    }
    for layer in layers {
        match layer {
            Layer::Picture(p) => p.channels.iter().for_each(|c| out.extend(c)),
            Layer::Bottom | Layer::Top(_) => (0..4).for_each(|_| out.extend(EMPTY)),
        }
    }
    Ok(())
}

/// 続けて重ねる、同じもの
#[derive(PartialEq)]
enum Kind<'a> {
    Image(&'a str),
    Cutout(&'a str),
    Shape(&'a Part),
    Text(&'a Part),
}

impl Kind<'_> {
    /// まとめるフォルダの名前
    fn folder(&self) -> Option<&'static str> {
        match self {
            Self::Image(_) => Some(tr!("コマ画像", "Panel images")),
            Self::Cutout(_) => Some(tr!("飛び出し画像", "Breakout images")),
            Self::Shape(Part::Balloon(_)) | Self::Text(Part::Balloon(_)) => {
                Some(tr!("フキダシ・文字", "Balloons and text"))
            }
            _ => None,
        }
    }

    fn name(&self) -> String {
        match self {
            Self::Image(id) => trf!("{id} 画像", "{id} image"),
            Self::Cutout(id) => trf!("{id} 飛び出し", "{id} breakout"),
            Self::Shape(Part::Balloon(id)) => trf!("{id} フキダシ", "{id} balloon"),
            Self::Text(Part::Balloon(id)) => trf!("{id} 文字", "{id} text"),
            Self::Shape(Part::Border) | Self::Text(Part::Border) => tr!("枠線", "Frames").into(),
            Self::Shape(Part::Number) | Self::Text(Part::Number) => tr!("ページ番号", "Page number").into(),
            Self::Shape(Part::Marks) | Self::Text(Part::Marks) => tr!("トンボ", "Crop marks").into(),
            Self::Shape(Part::Guide) | Self::Text(Part::Guide) => tr!("ガイド表示", "Guides").into(),
        }
    }
}

fn kind(item: &Item) -> Kind<'_> {
    match item {
        Item::Image { panel, cutout: true, .. } => Kind::Cutout(panel),
        Item::Image { panel, .. } => Kind::Image(panel),
        Item::Shapes { part, .. } => Kind::Shape(part),
        Item::Glyphs { part, .. } => Kind::Text(part),
    }
}

fn layers(scene: &Scene, options: Options) -> Result<Vec<Layer>, Error> {
    let (mut pixmap, to_px) = sheet(scene, options)?;
    let Color([r, g, b]) = scene.background;
    pixmap.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
    let mut out = vec![Layer::Picture(cut(tr!("紙", "Paper").into(), &pixmap))];
    let mut open = None;
    let mut scaled = |source: Source, part: crate::Part| part.scale(&source.load()?).map(std::sync::Arc::new);
    for items in scene.items.chunk_by(|a, b| kind(a) == kind(b)) {
        let kind = kind(&items[0]);
        if open != kind.folder() {
            out.extend(open.map(Layer::Top));
            open = kind.folder();
            out.extend(open.map(|_| Layer::Bottom));
        }
        pixmap.fill(tiny_skia::Color::TRANSPARENT);
        draw_items(&mut pixmap, items, &scene.fonts.list, to_px, &mut scaled)?;
        out.push(Layer::Picture(cut(kind.name(), &pixmap)));
    }
    out.extend(open.map(Layer::Top));
    Ok(out)
}

/// 描いてある範囲だけを切り出す
fn cut(name: String, pixmap: &Pixmap) -> Picture {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let pixels = pixmap.pixels();
    let drawn = |row: usize| -> Option<Range<usize>> {
        let row = &pixels[row * width..(row + 1) * width];
        let from = row.iter().position(|p| p.alpha() > 0)?;
        Some(from..row.iter().rposition(|p| p.alpha() > 0)? + 1)
    };
    let rows: Vec<_> = (0..height).filter_map(|y| Some((y, drawn(y)?))).collect();
    let (Some(top), Some(bottom)) = (rows.first().map(|r| r.0), rows.last().map(|r| r.0 + 1)) else {
        return Picture { name, rect: [0; 4], channels: std::array::from_fn(|_| vec![0, 0]) };
    };
    let left = rows.iter().map(|r| r.1.start).min().unwrap_or_default();
    let right = rows.iter().map(|r| r.1.end).max().unwrap_or_default();
    let mut planes: [Vec<u8>; 4] = std::array::from_fn(|_| Vec::with_capacity((right - left) * (bottom - top)));
    for y in top..bottom {
        for p in &pixels[y * width + left..y * width + right] {
            // 透明度をかける前の色に戻す
            let c = p.demultiply();
            for (plane, v) in planes.iter_mut().zip([c.alpha(), c.red(), c.green(), c.blue()]) {
                plane.push(v);
            }
        }
    }
    let channels = planes.map(|plane| {
        let (mut lengths, mut data) = (Vec::new(), Vec::new());
        pack(&plane, (right - left) as u32, &mut lengths, &mut data);
        [&1u16.to_be_bytes()[..], &lengths, &data].concat()
    });
    Picture { name, rect: [left, top, right, bottom].map(|v| v as u32), channels }
}

/// 1行ずつPackBitsで圧縮し、行ごとの長さと中身に分けて足す
fn pack(plane: &[u8], width: u32, lengths: &mut Vec<u8>, data: &mut Vec<u8>) {
    /// 1つの印で書ける長さの上限
    const MOST: usize = 128;
    for row in plane.chunks(width as usize) {
        let from = data.len();
        let mut at = 0;
        // 次に来る、同じ値の3つ以上の続き
        let run = |at: usize| row[at..].iter().take(MOST).take_while(|v| **v == row[at]).count();
        while at < row.len() {
            let same = run(at);
            if same >= 3 {
                data.extend([(257 - same) as u8, row[at]]);
                at += same;
                continue;
            }
            let end = (at + 1..row.len().min(at + MOST)).find(|i| run(*i) >= 3).unwrap_or(row.len().min(at + MOST));
            data.push((end - at - 1) as u8);
            data.extend(&row[at..end]);
            at = end;
        }
        // 1行は長くても3万pxなので、2バイトに収まる
        lengths.extend(((data.len() - from) as u16).to_be_bytes());
    }
}

fn long(out: &mut Vec<u8>, value: usize) -> Result<(), Error> {
    let value = u32::try_from(value)
        .map_err(|_| Error::Psd(tr!("大きすぎます。dpiを下げてください", "It is too large. Lower dpi").into()))?;
    out.extend(value.to_be_bytes());
    Ok(())
}

/// 長さを先に書いた、ひとまとまり
fn block(out: &mut Vec<u8>, write: impl FnOnce(&mut Vec<u8>) -> Result<(), Error>) -> Result<(), Error> {
    let mut inside = Vec::new();
    write(&mut inside)?;
    long(out, inside.len())?;
    out.extend(inside);
    Ok(())
}

fn pad(out: &mut Vec<u8>, to: usize) {
    while !out.len().is_multiple_of(to) {
        out.push(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_rows_can_be_read_back() {
        let rows: Vec<Vec<u8>> = vec![
            vec![7; 300],
            (0..300).map(|i| i as u8).collect(),
            (0..300).map(|i| if i % 9 < 4 { 1 } else { i as u8 }).collect(),
            (0..300).map(|i| (i / 2) as u8).collect(),
        ];
        let (mut lengths, mut data) = (vec![], vec![]);
        pack(&rows.concat(), 300, &mut lengths, &mut data);
        let mut at = 0;
        for (row, length) in rows.iter().zip(lengths.chunks(2)) {
            let end = at + usize::from(u16::from_be_bytes([length[0], length[1]]));
            let mut back = vec![];
            while at < end {
                let mark = data[at] as i8;
                if mark >= 0 {
                    let count = mark as usize + 1;
                    back.extend(&data[at + 1..at + 1 + count]);
                    at += 1 + count;
                } else {
                    back.extend(vec![data[at + 1]; (1 - isize::from(mark)) as usize]);
                    at += 2;
                }
            }
            assert_eq!(&back, row);
        }
    }
}
