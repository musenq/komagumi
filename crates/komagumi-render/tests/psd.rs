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
        "p1 画像",
        "p3 画像",
        "p5 画像",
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
    assert_eq!(folders, ["コマ画像", "フキダシ・文字"]);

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

#[test]
fn a_figure_out_of_its_frame_gets_its_own_layer() {
    let root = std::env::temp_dir().join(format!("komagumi-psd-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let two = |x: u32, y: u32| {
        let on = (20..140).contains(&x) && y > 30 || (200..280).contains(&x) && y > 90;
        image::Rgba([(x / 2) as u8, 120, 60, if on { 255 } else { 0 }])
    };
    image::RgbaImage::from_fn(300, 400, two).save(root.join("c.png")).unwrap();
    let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }, { height = 2, panels = [\"p2\"], slant = 9 }]\n\
                  [[panel]]\nid = \"p1\"\n[[panel]]\nid = \"p2\"\n\
                  cutout = { image = \"c.png\", edges = [\"top\"], at = [0.4, 0.4], pick = [0.8, 0.8], flip = true }\n";
    let project = Project {
        root: root.clone(),
        ..Project::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sample")).unwrap()
    };
    let scene = compose(&project, &project.parse_page(1, source).unwrap()).unwrap();
    let options = Options { dpi: 60.0, area: Area::Trim };
    save(&scene, options, &root.join("a.psd"), Format::Psd).unwrap();
    let png = render(&scene, options).unwrap();

    let data = std::fs::read(root.join("a.psd")).unwrap();
    std::fs::remove_dir_all(&root).unwrap();

    let psd = Psd::from_bytes(&data).unwrap();
    let names: Vec<_> = psd.layers().iter().rev().map(|l| l.name()).collect();
    assert_eq!(names, ["紙", "枠線", "p2 飛び出し"]);
    let layer = psd.layers().iter().find(|l| l.name() == "p2 飛び出し").unwrap();
    let inside = layer.rgba().chunks(4).filter(|p| p[3] > 0).count();

    // 選んだ1人だけが、PNGと同じ大きさで入る
    let figure = |p: &&[u8]| (100..150).contains(&p[0]) && p[1].abs_diff(120) < 8 && p[2].abs_diff(60) < 8;
    let on_png = png.rgb.chunks(3).filter(figure).count();
    assert!(on_png > 5000 && on_png.abs_diff(inside) * 25 < on_png, "{on_png} {inside}");
}
