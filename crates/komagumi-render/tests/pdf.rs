//! PDFを別のプログラム（hayro）で描き、PNGと同じ見た目になるか調べる。

use std::path::Path;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf as Reader;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use komagumi_core::manuscript::{PageNumber, Style, TextColor, parse_book};
use komagumi_core::press::{Press, compose_for};
use komagumi_core::scene::{Color, Item, Shadow};
use komagumi_core::{Project, Scene, compose};
use komagumi_render::pdf::{Options as PdfOptions, Pdf};
use komagumi_render::{Area, Options, Rendered, render};

fn sample() -> Project {
    Project::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sample")).unwrap()
}

fn pdf(project: &Project, pages: &[u32]) -> Vec<u8> {
    let mut pdf =
        Pdf::new(PdfOptions { title: project.book.title.clone(), rtl: true, bleed: true, ..PdfOptions::default() });
    for n in pages {
        pdf.add_page(&compose(project, &project.page(*n).unwrap()).unwrap()).unwrap();
    }
    pdf.finish().unwrap()
}

/// `size`px角のますごとの平均の明るさ
fn blocks(pixels: &[u8], channels: usize, [w, h]: [usize; 2], width: usize, size: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for by in 0..h / size {
        for bx in 0..w / size {
            let sum: u32 = (0..size * size)
                .map(|i| u32::from(pixels[((by * size + i / size) * width + bx * size + i % size) * channels]))
                .sum();
            out.push(sum as f32 / (size * size) as f32);
        }
    }
    out
}

/// PDFとPNGで、明るさが最も違うますの差
fn difference(pdf: &[u8], pngs: &[Scene]) -> f32 {
    let reader = Reader::new(pdf.to_vec()).unwrap();
    assert_eq!(reader.pages().len(), pngs.len());
    let cache = RenderCache::new();
    let mut worst = 0.0f32;
    for (page, scene) in reader.pages().iter().zip(pngs) {
        let png = render(scene, Options { dpi: 144.0, area: Area::Bleed }).unwrap();
        let scale = PixmapSettings { x_scale: 2.0, y_scale: 2.0, bg_color: WHITE };
        let drawn = hayro::render(page, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &scale);
        let (w, h) = (usize::from(drawn.width()), usize::from(drawn.height()));
        assert!(w.abs_diff(png.width as usize) <= 2 && h.abs_diff(png.height as usize) <= 2);

        // 縁のぼかし方は描くプログラムで違うので、文字1つより少し小さいますの平均で比べる
        let size = [w.min(png.width as usize), h.min(png.height as usize)];
        let a = blocks(drawn.data_as_u8_slice(), 4, size, w, 12);
        let b = blocks(&png.rgb, 3, size, png.width as usize, 12);
        worst = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(worst, f32::max);
    }
    worst
}

const SAME: f32 = 40.0;

#[test]
fn pdf_looks_the_same_as_png() {
    let project = sample();
    let pages = project.page_numbers().unwrap();
    let scenes: Vec<_> = pages.iter().map(|n| compose(&project, &project.page(*n).unwrap()).unwrap()).collect();
    let worst = difference(&pdf(&project, &pages), &scenes);
    assert!(worst < SAME, "明るさが最大{worst}違います");
}

/// 寝かせた欧文、横につぶした縦中横、倍率とずらしのある書体
#[test]
fn transformed_glyphs_land_in_the_same_place() {
    let mut project = sample();
    project.book.styles.get_mut("mixed").unwrap().kana.as_mut().unwrap().shift = 0.15;
    let scene = |text: &str| {
        let source = format!(
            "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n\
             [[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.5, 0.5]\nstyle = \"mixed\"\nfont_scale = 2\n\
             text = \"{text}\"\n"
        );
        compose(&project, &project.parse_page(1, &source).unwrap()).unwrap()
    };
    let text = "Claude Codeで\\n888点と10%!?\\n2026年の海《うみ》";
    let drawn = scene(text);
    let kinds: Vec<_> = drawn
        .items
        .iter()
        .filter_map(|i| if let Item::Glyphs { glyphs, .. } = i { Some(glyphs) } else { None })
        .flatten()
        .map(|g| g.matrix)
        .collect();
    assert!(kinds.iter().any(|m| m[0] == 0.0), "寝かせた字がない");
    assert!(kinds.iter().any(|m| m[0] > 0.0 && m[0] < -m[3] * 0.95), "つぶした字がない");

    let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
    pdf.add_page(&drawn).unwrap();
    let pdf = pdf.finish().unwrap();
    let worst = difference(&pdf, &[drawn]);
    assert!(worst < SAME, "明るさが最大{worst}違います");
    // この比べ方で、1文字の違いに気づけること
    for other in [text.replace("888", "808"), text.replace("Code", "Cade"), text.replace('年', "月")] {
        assert!(difference(&pdf, &[scene(&other)]) > SAME, "{other}");
    }
}

/// 英語の大文字、斜体と、傾けた書体での強調
#[test]
fn english_lettering_looks_the_same() {
    let book = "schema = 1\nlanguage = \"en\"\n[styles.shout]\nfont = \"bangers\"\nsize = 30\nuppercase = true\n";
    let project = Project { root: ".".into(), book: parse_book(book, "b").unwrap() };
    let scene = |[speech, shout]: [&str; 2]| {
        let source = format!(
            "schema = 1\n[[balloon]]\nid = \"b1\"\npanel = \"page\"\nat = [0.5, 0.35]\nfont_scale = 5\ntext = \"{speech}\"\n\
             [[balloon]]\nid = \"b2\"\npanel = \"page\"\nat = [0.5, 0.85]\nshape = \"burst\"\nstyle = \"shout\"\n\
             font_scale = 3\ntext = \"{shout}\"\n"
        );
        compose(&project, &project.parse_page(1, &source).unwrap()).unwrap()
    };
    let drawn = scene(["I think it's **really** mine.", "Watch **out**!"]);
    let mut pdf = Pdf::new(PdfOptions { bleed: true, language: project.book.language, ..PdfOptions::default() });
    pdf.add_page(&drawn).unwrap();
    let pdf = pdf.finish().unwrap();
    let worst = difference(&pdf, &[drawn]);
    assert!(worst < SAME, "明るさが最大{worst}違います");
    // 強調があるかどうかの違いに気づけること
    for other in [["I think it's really mine.", "Watch **out**!"], ["I think it's **really** mine.", "Watch out!"]] {
        assert!(difference(&pdf, &[scene(other)]) > SAME, "{other:?}");
    }
    assert!(pdf.windows(8).any(|w| w == b"Lang(en)"));
}

/// 色の付いた文字と線、回した文字、横書き
#[test]
fn colored_and_turned_text_looks_the_same() {
    let mut project = sample();
    project.book.page.border_color = Color([0x38, 0x42, 0x50]);
    let mut style = project.book.styles["normal"].clone();
    // 赤の明るさで比べるので、赤だけが違う色にする
    (style.color, style.outline, style.outline_color) = (Color([0, 200, 200]).into(), 1.0, Color([255, 200, 200]));
    project.book.styles.insert("cold".into(), style);
    let scene = |angle: f32, horizontal: bool| {
        let source = format!(
            "schema = 1\n[layout]\ntop = 12\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n\
             [[balloon]]\nid = \"b1\"\npanel = \"page\"\nat = [0.5, 0.5]\nshape = \"none\"\nstyle = \"cold\"\n\
             font_scale = 3\nangle = {angle}\nhorizontal = {horizontal}\ntext = \"轟音《ごうおん》!!\\nドーンAbc\"\n"
        );
        compose(&project, &project.parse_page(1, &source).unwrap()).unwrap()
    };
    for (angle, horizontal) in [(-20.0, false), (35.0, true)] {
        let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
        pdf.add_page(&scene(angle, horizontal)).unwrap();
        let pdf = pdf.finish().unwrap();
        let worst = difference(&pdf, &[scene(angle, horizontal)]);
        assert!(worst < SAME, "明るさが最大{worst}違います");
        assert!(difference(&pdf, &[scene(angle + 4.0, horizontal)]) > SAME);
    }
}

/// コマの枠で切った、塗りの透ける形、しっぽ、影とフチのある文字。へこんだコマでも、外には何も出ない
#[test]
fn balloons_kept_inside_the_frame_look_the_same() {
    let mut project = sample();
    let style = project.book.styles["normal"].clone();
    let black = Color([0, 0, 0]);
    let shadow = Some(Shadow { offset: [4.0, 4.0], color: black, opacity: 0.5 });
    let solid = Style { balloon_shadow: shadow, double_border: 2.0, ..style.clone() };
    let clear = Style { fill_opacity: 0.5, fill_color: Color([90, 90, 90]), ..solid.clone() };
    let sfx = Style { outline: 1.0, outline_color: Color([120, 120, 120]), shadow, ..style };
    project.book.styles.extend([("solid".into(), solid), ("clear".into(), clear), ("sfx".into(), sfx)]);
    let scene = |clip: bool| {
        let balloon = |id: &str, style: &str, shape: &str, at: [f32; 2]| {
            format!(
                "[[balloon]]\nid = \"{id}\"\npanel = \"p1\"\nat = {at:?}\nstyle = \"{style}\"\nshape = \"{shape}\"\n\
                 clip = {clip}\nsize = [60, 50]\nfont_scale = 2\ntext = \"ドドン\"\n"
            )
        };
        let source = format!(
            "schema = 1\n[[panel]]\nid = \"p1\"\npolygon = [[40, 40], [140, 40], [140, 120], [90, 120], [90, 210], [40, 210]]\n{}{}{}{}",
            balloon("b1", "solid", "ellipse", [0.0, 0.1]) + "tail_to = [-0.3, 0.3]\n",
            balloon("b2", "clear", "burst", [1.0, 0.1]),
            balloon("b3", "clear", "flash", [0.0, 0.8]),
            balloon("s1", "sfx", "none", [0.5, 0.48]),
        );
        compose(&project, &project.parse_page(1, &source).unwrap()).unwrap()
    };
    let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
    pdf.add_page(&scene(true)).unwrap();
    let pdf = pdf.finish().unwrap();
    let worst = difference(&pdf, &[scene(true)]);
    assert!(worst < SAME, "明るさが最大{worst}違います");
    assert!(difference(&pdf, &[scene(false)]) > SAME);

    // 枠線の外側の縁より外は、紙の色のまま。枠線は、どこも同じ太さで残る
    let dpi = 127.0;
    let [cut, free] = [true, false].map(|c| render(&scene(c), Options { dpi, area: Area::Trim }).unwrap());
    let px = |r: &Rendered, x: f32, y: f32| r.rgb[((y * 5.0) as u32 * r.width + (x * 5.0) as u32) as usize * 3];
    for at in [[36.0, 60.0], [144.0, 55.0], [36.0, 170.0], [95.0, 125.0]] {
        assert_eq!(px(&cut, at[0], at[1]), 255, "{at:?}");
    }
    assert!(px(&free, 144.0, 55.0) < 255 && px(&free, 95.0, 125.0) < 255);
    let line = |r: &Rendered, y: f32| (0..25).filter(|i| px(r, 37.5 + *i as f32 * 0.2, y) < 60).count();
    assert!(line(&cut, 62.0) >= 3, "{}", line(&cut, 62.0));
}

/// 色の付いた紙、角の丸い透ける箱としっぽ、二重のフチと影、字間、ページ番号
#[test]
fn decorated_pages_look_the_same() {
    let mut project = sample();
    let red = |v: u8| Color([v, 128, 128]);
    project.book.page.background_color = red(150);
    project.book.page.page_number = Some(PageNumber::Simple(true));
    let style = project.book.styles["normal"].clone();
    let shadow = Some(Shadow { offset: [3.0, 3.0], color: red(0), opacity: 0.5 });
    let pill =
        Style { fill_color: red(250), fill_opacity: 0.6, corner_radius: 9.0, border_width: 2.0, ..style.clone() };
    let sfx = Style { outline: 1.0, outer_outline: 2.0, letter_spacing: 0.3, color: red(255).into(), shadow, ..style };
    project.book.styles.extend([("pill".to_string(), pill), ("sfx".to_string(), sfx)]);
    let scene = |shapes: &str| {
        let source = format!(
            "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n\
             [[balloon]]\nid = \"b0\"\npanel = \"p1\"\nat = [0.5, 0.35]\nstyle = \"sfx\"\nshape = \"none\"\n\
             font_scale = 3\ntext = \"ドドドド\"\n{shapes}"
        );
        compose(&project, &project.parse_page(1, &source).unwrap()).unwrap()
    };
    let shape = |id: &str, shape: &str, at: [f32; 2]| {
        format!(
            "[[balloon]]\nid = \"{id}\"\npanel = \"p1\"\nat = {at:?}\nstyle = \"pill\"\nshape = \"{shape}\"\n\
             size = [50, 40]\ntail_to = [0.5, 0.95]\ntext = \"はい\"\n"
        )
    };
    let kinds = [("box", [0.5, 0.3]), ("ellipse", [0.25, 0.6]), ("burst", [0.75, 0.6]), ("cloud", [0.5, 0.75])];
    let all: String = kinds.iter().map(|(kind, at)| shape(kind, kind, *at)).collect();
    let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
    pdf.add_page(&scene(&all)).unwrap();
    let pdf = pdf.finish().unwrap();
    let worst = difference(&pdf, &[scene(&all)]);
    assert!(worst < SAME, "明るさが最大{worst}違います");

    // しっぽと本体が重なる所も、本体の中と同じ濃さになる
    let place = Area::Rect([60.0, 60.0, 120.0, 240.0]);
    let tail = render(&scene(&shape("b", "box", [0.5, 0.6])), Options { dpi: 72.0, area: place }).unwrap();
    let (x, light) = (tail.width / 2, |x: u32, y: u32| tail.rgb[((y * tail.width + x) * 3) as usize]);
    let body: Vec<u8> = (0..tail.height).map(|y| light(x, y)).skip_while(|v| *v != 210).collect();
    assert!(body.len() > 100 && body.iter().filter(|v| **v == 210).count() > 100, "{body:?}");
    assert!(body.iter().all(|v| *v <= 211), "透ける塗りが二重になっています");
}

/// 2色の文字、フキダシの影、二重の線、つないだフキダシ、ゆれた線、フラッシュ
#[test]
fn newer_looks_are_the_same() {
    let mut project = sample();
    let red = |v: u8| Color([v, 128, 128]);
    project.book.page.background_color = red(150);
    let style = project.book.styles["normal"].clone();
    let balloon_shadow = Some(Shadow { offset: [4.0, 4.0], color: red(0), opacity: 0.6 });
    let base = Style { border_width: 1.5, double_border: 2.0, balloon_shadow, ..style.clone() };
    let clear = Style { fill_color: red(250), fill_opacity: 0.5, ..base.clone() };
    let sfx = Style { color: TextColor::Gradient([red(0), red(255)]), ..style };
    let styles = [("solid", base), ("clear", clear), ("sfx", sfx)];
    project.book.styles.extend(styles.map(|(name, style)| (name.to_string(), style)));
    let scene = |angle: f32, more: &str| {
        let source = format!(
            "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n\
             [[balloon]]\nid = \"s\"\npanel = \"p1\"\nat = [0.5, 0.25]\nstyle = \"sfx\"\nshape = \"none\"\n\
             font_scale = 6\nangle = {angle}\ntext = \"■■\\n■■\"\n{more}"
        );
        compose(&project, &project.parse_page(1, &source).unwrap()).unwrap()
    };
    let shape = |id: &str, shape: &str, style: &str, at: [f32; 2], more: &str| {
        format!(
            "[[balloon]]\nid = \"{id}\"\npanel = \"p1\"\nat = {at:?}\nstyle = \"{style}\"\nshape = \"{shape}\"\n\
             size = [40, 40]\ntext = \"はい\"\n{more}\n"
        )
    };
    let all = [
        shape("a", "ellipse", "solid", [0.8, 0.55], "tail_to = [0.9, 0.95]"),
        shape("b", "wavy", "solid", [0.5, 0.65], "connect_to = \"a\""),
        shape("c", "ellipse", "clear", [0.2, 0.5], ""),
        shape("d", "box", "clear", [0.2, 0.8], "connect_to = \"c\"\ntail_to = [0.45, 0.95]"),
        shape("e", "flash", "solid", [0.7, 0.88], ""),
    ]
    .concat();
    let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
    pdf.add_page(&scene(30.0, &all)).unwrap();
    let pdf = pdf.finish().unwrap();
    let worst = difference(&pdf, &[scene(30.0, &all)]);
    assert!(worst < SAME, "明るさが最大{worst}違います");
    // 色の移る向きと、つなぎ目の違いに気づけること
    assert!(difference(&pdf, &[scene(-150.0, &all)]) > SAME);
    assert!(difference(&pdf, &[scene(30.0, &all.replace("connect_to = \"c\"", ""))]) > SAME);
}

#[test]
fn marks_and_numbers_for_printing_look_the_same() {
    let project = sample();
    let whole = Press { marks: true, numbers: true, ..Press::default() };
    // とじる側には塗り足しのない、Amazonのペーパーバックの形
    let book = Press { open_spine: true, bleed: Some(3.2), ..Press::default() };
    for press in [whole, book] {
        let scenes: Vec<_> =
            [1, 2].map(|n| compose_for(&project, &project.page(n).unwrap(), press).unwrap()).into_iter().collect();
        let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
        scenes.iter().for_each(|s| pdf.add_page(s).unwrap());
        let worst = difference(&pdf.finish().unwrap(), &scenes);
        assert!(worst < SAME, "{press:?}: 明るさが最大{worst}違います");
    }
}

#[test]
fn text_stays_text_and_the_output_is_repeatable() {
    let project = sample();
    let first = pdf(&project, &[1]);
    let has = |key: &[u8]| first.windows(key.len()).any(|w| w == key);
    assert!(has(b"/ToUnicode") && has(b"/TrimBox") && has(b"/BleedBox"));
    assert!(first == pdf(&project, &[1]), "同じ原稿から違うPDFができました");
}

/// JPEGはそのまま、透明のあるPNGは画素に直して埋め込む
#[test]
fn images_land_in_the_same_place() {
    let mut project = sample();
    project.root = std::env::temp_dir().join(format!("komagumi-pdf-{}", std::process::id()));
    std::fs::create_dir_all(&project.root).unwrap();
    let shade = |x: u32, y: u32| if (x / 100 + y / 150) % 2 == 0 { 40 + (x / 5) as u8 } else { 230 };
    image::RgbImage::from_fn(900, 700, |x, y| image::Rgb([shade(x, y), 90, 200]))
        .save(project.root.join("a.jpg"))
        .unwrap();
    image::RgbaImage::from_fn(700, 900, |x, y| image::Rgba([shade(x, y), 60, 60, (y / 4) as u8]))
        .save(project.root.join("b.png"))
        .unwrap();
    let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\", \"p2\"], lean = [20] }]\n\
                  [[panel]]\nid = \"p1\"\nimage = \"a.jpg\"\nfocus = [0.3, 0.6]\nzoom = 1.5\nbleed = [\"top\", \"right\"]\n\
                  [[panel]]\nid = \"p2\"\nimage = \"b.png\"\nflip = true\nzoom = 1.2\nfocus = [0.2, 0.5]\n";
    let scene = compose(&project, &project.parse_page(1, source).unwrap()).unwrap();
    let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
    pdf.add_page(&scene).unwrap();
    let pdf = pdf.finish().unwrap();
    let worst = difference(&pdf, &[scene]);
    std::fs::remove_dir_all(&project.root).unwrap();
    assert!(pdf.windows(10).any(|w| w == b"/DCTDecode"), "JPEGのまま埋め込まれていない");
    assert!(worst < SAME, "明るさが最大{worst}違います");
}

/// 枠から飛び出す絵。2人のうち1人だけを、左右反転して使う
#[test]
fn figures_out_of_their_frames_look_the_same() {
    let mut project = sample();
    project.root = std::env::temp_dir().join(format!("komagumi-pdf-cutout-{}", std::process::id()));
    std::fs::create_dir_all(&project.root).unwrap();
    let two = |x: u32, y: u32| {
        let on = (20..140).contains(&x) && y > 30 || (200..280).contains(&x) && y > 90;
        image::Rgba([(y / 2) as u8, 120, 60, if on { 255 } else { 0 }])
    };
    image::RgbaImage::from_fn(300, 400, two).save(project.root.join("c.png")).unwrap();
    let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"], slant = 20 }, { height = 2, panels = [\"p2\"] }]\n\
                  [[panel]]\nid = \"p1\"\n[[panel]]\nid = \"p2\"\n\
                  cutout = { image = \"c.png\", edges = [\"top\"], at = [0.1, 0.4], pick = [0.8, 0.8], flip = true }\n";
    let scene = compose(&project, &project.parse_page(1, source).unwrap()).unwrap();
    let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
    pdf.add_page(&scene).unwrap();
    let worst = difference(&pdf.finish().unwrap(), &[scene]);
    std::fs::remove_dir_all(&project.root).unwrap();
    assert!(worst < SAME, "明るさが最大{worst}違います");
}

/// 写真のような絵はJPEGにして小さくし、見た目は変えない。小さくならない線画と、`lossless` のときはそのまま
#[test]
fn large_images_are_made_smaller() {
    let mut project = sample();
    project.root = std::env::temp_dir().join(format!("komagumi-small-{}", std::process::id()));
    std::fs::create_dir_all(&project.root).unwrap();
    // なめらかな色に、細かいざらつきを足す
    let noise = |x: u32, y: u32| (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) as u8 % 12;
    image::RgbImage::from_fn(900, 1200, |x, y| {
        image::Rgb([(x / 5) as u8 + noise(x, y), (y / 6) as u8 + noise(y, x), 120 + noise(x + y, x)])
    })
    .save(project.root.join("photo.png"))
    .unwrap();
    image::RgbImage::from_fn(900, 1200, |x, _| image::Rgb([if x % 300 < 150 { 0 } else { 255 }; 3]))
        .save(project.root.join("line.png"))
        .unwrap();
    let write = |name: &str, lossless| {
        let source = format!(
            "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n\
             image = \"{name}\"\n"
        );
        let scene = compose(&project, &project.parse_page(1, &source).unwrap()).unwrap();
        let mut pdf = Pdf::new(PdfOptions { bleed: true, lossless, ..PdfOptions::default() });
        pdf.add_page(&scene).unwrap();
        (pdf.finish().unwrap(), scene)
    };
    let jpeg = |pdf: &[u8]| pdf.windows(10).any(|w| w == b"/DCTDecode");
    let ((small, scene), (full, _), (line, _)) =
        (write("photo.png", false), write("photo.png", true), write("line.png", false));
    let worst = difference(&small, &[scene]);
    std::fs::remove_dir_all(&project.root).unwrap();
    // 文字も線もない絵なので、もっと近いはず
    assert!(worst < 5.0, "明るさが最大{worst}違います");
    assert!(jpeg(&small) && !jpeg(&full) && !jpeg(&line));
    assert!(small.len() * 2 < full.len(), "{} / {}", small.len(), full.len());
}

/// 白黒の絵は、PNGでもPDFでもグレースケールになる。色が少しでもあればカラーのまま
#[test]
fn black_and_white_art_is_written_in_gray() {
    let mut project = sample();
    project.root = std::env::temp_dir().join(format!("komagumi-gray-{}", std::process::id()));
    std::fs::create_dir_all(&project.root).unwrap();
    // 網点のある線画、なめらかな濃淡、透明のある絵、1か所だけ色のある絵
    let dots = |x: u32, y: u32| if x % 6 < 3 && y % 6 < 3 || x % 90 < 4 { 0 } else { 255 };
    let at = |name: &str| project.root.join(name);
    image::RgbImage::from_fn(900, 1200, |x, y| image::Rgb([dots(x, y); 3])).save(at("line.png")).unwrap();
    let smooth = |x: u32, y: u32| (x / 5) as u8 + (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) as u8 % 12;
    image::RgbImage::from_fn(900, 1200, |x, y| image::Rgb([smooth(x, y); 3])).save(at("soft.png")).unwrap();
    image::RgbaImage::from_fn(900, 1200, |x, y| {
        let v = dots(x, y);
        image::Rgba([v, v, v, (y / 5) as u8])
    })
    .save(at("clear.png"))
    .unwrap();
    image::RgbImage::from_fn(900, 1200, |x, y| {
        if x.abs_diff(450) + y.abs_diff(600) < 40 { image::Rgb([200, 0, 0]) } else { image::Rgb([dots(x, y); 3]) }
    })
    .save(at("spot.png"))
    .unwrap();

    let has = |pdf: &[u8], word: &str| pdf.windows(word.len()).any(|w| w == word.as_bytes());
    for (name, is_gray, jpeg) in
        [("line.png", true, false), ("soft.png", true, true), ("clear.png", true, false), ("spot.png", false, false)]
    {
        let source = format!(
            "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n\
             image = \"{name}\"\n"
        );
        let mut scene = compose(&project, &project.parse_page(1, &source).unwrap()).unwrap();
        let mut pdf = Pdf::new(PdfOptions { bleed: true, ..PdfOptions::default() });
        pdf.add_page(&scene).unwrap();
        let pdf = pdf.finish().unwrap();
        assert_eq!((has(&pdf, "/DeviceRGB"), has(&pdf, "/DCTDecode") && is_gray), (!is_gray, jpeg), "{name}");
        let png = render(&scene, Options { dpi: 100.0, area: Area::Trim }).unwrap();
        png.save_png(&at("out.png")).unwrap();
        let color = image::ImageReader::open(at("out.png")).unwrap().decode().unwrap().color();
        assert_eq!(color.has_color(), !is_gray, "{name}");
        assert_eq!(image::open(at("out.png")).unwrap().into_rgb8().into_raw(), png.rgb, "{name}");

        // 印刷の注意は、白黒の絵だけ。普通の注意と二重に出さない
        komagumi_render::print::check(&mut scene);
        let notes: Vec<_> = scene.diagnostics.iter().map(|d| d.message.contains("印刷")).collect();
        assert_eq!(notes, [is_gray], "{name}");
        let worst = difference(&pdf, &[scene]);
        assert!(worst < SAME, "{name}: 明るさが最大{worst}違います");
    }
    std::fs::remove_dir_all(&project.root).unwrap();
}
