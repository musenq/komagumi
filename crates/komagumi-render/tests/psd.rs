//! PSDを別のライブラリ（psd）で読み、レイヤーを重ねるとPNGと同じ見た目になるか調べる。

use std::path::Path;

use komagumi_core::manuscript::PageNumber;
use komagumi_core::scene::{Color, Shadow};
use komagumi_core::{Project, compose};
use komagumi_render::{Area, Format, Options, render, save};
use psd::Psd;

#[test]
fn stacked_layers_look_the_same_as_png() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sample");
    let mut project = Project::open(root).unwrap();
    project.book.page.background_color = Color([0xfd, 0xf6, 0xec]);
    project.book.page.page_number = Some(PageNumber::Simple(true));
    let style = project.book.styles.get_mut("mixed").unwrap();
    (style.fill_opacity, style.balloon_shadow, style.double_border) = (0.6, Some(Shadow::default()), 1.0);
    let scene = compose(&project, &project.page(2).unwrap()).unwrap();
    let options = Options { dpi: 100.0, area: Area::Bleed };
    let file = std::env::temp_dir().join(format!("komagumi-{}.psd", std::process::id()));
    let [width, height] = save(&scene, options, &file, Format::Psd).unwrap();
    let data = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();

    let psd = Psd::from_bytes(&data).unwrap();
    let png = render(&scene, options).unwrap();
    assert_eq!((psd.width(), psd.height()), (width, height));
    assert_eq!((png.width, png.height), (width, height));
    // このライブラリは、上のレイヤーから順に返す
    let layers: Vec<_> = psd.layers().iter().rev().collect();
    let names: Vec<_> = layers.iter().map(|l| l.name()).collect();
    let expected = [
        "紙",
        "p1 絵",
        "p3 絵",
        "p5 絵",
        "枠線",
        "b1 フキダシ",
        "b1 文字",
        "b2 フキダシ",
        "b2 文字",
        "s1 文字",
        "b3 フキダシ",
        "b3 文字",
        "n1 フキダシ",
        "n1 文字",
        "b4 フキダシ",
        "b4 文字",
        "ページ番号",
    ];
    assert_eq!(names, expected);
    let mut folders: Vec<_> = psd.groups().values().map(|g| g.name().to_owned()).collect();
    folders.sort();
    assert_eq!(folders, ["コマの絵", "フキダシと文字"]);

    let mut stacked = vec![0.0f32; (width * height * 3) as usize];
    for layer in layers {
        for (to, from) in stacked.chunks_mut(3).zip(layer.rgba().chunks(4)) {
            let alpha = f32::from(from[3]) / 255.0;
            (0..3).for_each(|i| to[i] = to[i] * (1.0 - alpha) + f32::from(from[i]) * alpha);
        }
    }
    let worst = stacked.iter().zip(&png.rgb).map(|(a, b)| (a - f32::from(*b)).abs()).fold(0.0, f32::max);
    assert!(worst < 6.0, "最大{worst}違います");
    // レイヤーを読まないソフトのための、1枚にした絵
    let flat = psd.rgba();
    assert!(flat.chunks(4).zip(png.rgb.chunks(3)).all(|(a, b)| a[..3] == *b));
}
