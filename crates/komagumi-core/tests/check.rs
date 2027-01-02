//! 検査のルールごとに、見つけることと、示した直し方で本当に直ることを確かめる。

use std::path::PathBuf;

use komagumi_core::compose::{Guides, scene};
use komagumi_core::diagnostic::{Rule, Severity};
use komagumi_core::edit::{Edit, apply_to_page};
use komagumi_core::layout::Polygon;
use komagumi_core::manuscript::{Language, parse_book};
use komagumi_core::scene::{Item, flatten};
use komagumi_core::show::show;
use komagumi_core::{Diagnostic, Project, Scene, arrange, compose};

/// テストごとの作品フォルダ。終わったら消す
struct Work {
    root: PathBuf,
    book: &'static str,
}

impl Work {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("komagumi-check-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        Self { root, book: "schema = 1\n" }
    }

    /// 指定した寸法の画像を作る
    fn image(self, w: u32, h: u32) -> Self {
        image::RgbImage::new(w, h).save(self.root.join("a.png")).unwrap();
        self
    }

    /// 透明な中に、人物の代わりの四角 [左, 上, 右, 下] を置いた画像を作る
    fn figure(self, name: &str, [w, h]: [u32; 2], [l, t, r, b]: [u32; 4]) -> Self {
        let solid = |x, y| (l..r).contains(&x) && (t..b).contains(&y);
        let draw = |x, y| image::Rgba([200, 90, 60, if solid(x, y) { 255 } else { 0 }]);
        image::RgbaImage::from_fn(w, h, draw).save(self.root.join(name)).unwrap();
        self
    }

    fn project(&self) -> Project {
        Project { root: self.root.clone(), book: parse_book(self.book, "komagumi.toml").unwrap() }
    }

    fn check(&self, page: &str) -> Vec<Diagnostic> {
        let project = self.project();
        arrange(&project, &project.parse_page(1, page).unwrap()).unwrap().diagnostics
    }

    /// `rule` だけが見つかることを確かめる
    fn only(&self, rule: Rule, page: &str) -> Diagnostic {
        let mut found = self.check(page);
        assert_eq!(found.iter().map(|d| d.rule).collect::<Vec<_>>(), [rule], "{found:#?}");
        assert!(!found[0].hint.is_empty());
        found.remove(0)
    }

    /// `rule` が見つかり、示された直し方のどれを使っても、何も見つからなくなることを確かめる
    fn fixed(&self, rule: Rule, page: &str) -> Diagnostic {
        let d = self.only(rule, page);
        assert!(!d.fixes.is_empty(), "{d:?}");
        for fix in &d.fixes {
            // JSONを通しても同じ編集命令に戻る
            let json = serde_json::to_string(fix).unwrap();
            let edit: Edit = serde_json::from_str(&json).unwrap();
            let edited = apply_to_page(&self.project(), 1, page, &[edit]).unwrap();
            assert_eq!(self.check(&edited), [], "{json}\n{edited}");
        }
        d
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn page(panel: &str, balloons: &str) -> String {
    format!(
        "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n[[panel]]\nid = \"p1\"\n{panel}\n{balloons}"
    )
}

fn balloon(id: &str, at: [f32; 2], rest: &str) -> String {
    format!("[[balloon]]\nid = \"{id}\"\npanel = \"p1\"\nat = {at:?}\n{rest}\n")
}

#[test]
fn a_clean_page_has_nothing_to_report() {
    let page = page("", &balloon("b1", [0.7, 0.3], "tail_to = [0.5, 0.5]\ntext = \"はい\""));
    assert_eq!(Work::new("clean").check(&page), []);
}

#[test]
fn text_overflow() {
    let d = Work::new("overflow").fixed(
        Rule::TextOverflow,
        &page("", &balloon("b1", [0.5, 0.5], "size = [20, 32]\ntext = \"あいうえおか\\nきくけこさし\"")),
    );
    assert_eq!((d.severity, d.target.as_str(), d.fixes.len()), (Severity::Error, "p1/b1", 2));
}

#[test]
fn text_in_a_fixed_size_is_folded_to_fit() {
    let text = "今日はとてもいい天気なので散歩に行こう";
    let sized = |size: &str| page("", &balloon("b1", [0.5, 0.5], &format!("size = {size}\ntext = \"{text}\"")));
    let work = Work::new("fold");
    for size in ["[34, 80]", "[60, 45]"] {
        assert_eq!(work.check(&sized(size)), [], "{size}");
    }
}

#[test]
fn missing_glyph() {
    let d = Work::new("glyph").only(Rule::MissingGlyph, &page("", &balloon("b1", [0.5, 0.5], "text = \"あ😀\"")));
    assert!(d.message.contains("😀") && d.message.contains("antique"));
}

#[test]
fn out_of_page() {
    let work = Work::new("page");
    for at in [[1.08, 0.5], [0.5, -0.05], [-0.08, 1.05]] {
        work.fixed(Rule::OutOfPage, &page("", &balloon("b1", at, "text = \"はい\"")));
    }
}

#[test]
fn text_too_small() {
    Work::new("small")
        .fixed(Rule::TextTooSmall, &page("", &balloon("b1", [0.5, 0.5], "font_scale = 0.5\ntext = \"はい\"")));
}

#[test]
fn tail_target() {
    let work = Work::new("tail");
    let tail = |shape: &str, tip: &str| {
        page("", &balloon("b1", [0.5, 0.5], &format!("shape = \"{shape}\"\ntail_to = {tip}\ntext = \"はい\"")))
    };
    // フキダシの中、コマの外、しっぽを描けない形
    work.fixed(Rule::TailTarget, &tail("ellipse", "[0.51, 0.5]"));
    work.fixed(Rule::TailTarget, &tail("cloud", "[1.04, 0.5]"));
    work.fixed(Rule::TailTarget, &tail("none", "[0.7, 0.7]"));
}

#[test]
fn low_resolution() {
    // コマは156×229mm。200dpiには1229×1804pxが要る
    let work = Work::new("dpi").image(1000, 1468);
    let d = work.only(Rule::LowResolution, &page("image = \"a.png\"", ""));
    assert!(d.fixes.is_empty() && d.hint.contains("1229×"), "{d:?}");
    let work = Work::new("dpi-zoom").image(1500, 2202);
    work.fixed(Rule::LowResolution, &page("image = \"a.png\"\nzoom = 2.0", ""));
}

#[test]
fn image_unreadable() {
    let d = Work::new("image").only(Rule::ImageUnreadable, &page("image = \"none.png\"", ""));
    assert!(d.severity == Severity::Error && d.message.contains("none.png"));
}

#[test]
fn images_must_be_inside_the_project() {
    let work = Work::new("outside").image(3000, 3000);
    assert_eq!(work.check(&page("image = \"./a.png\"", "")), []);
    // 読める画像でも、外を通る書き方は受け付けない
    let folder = work.root.file_name().unwrap().to_str().unwrap();
    let absolute = work.root.join("a.png").display().to_string();
    for path in [format!("../{folder}/a.png"), absolute] {
        let d = work.only(Rule::ImageUnreadable, &page(&format!("image = '{path}'"), ""));
        assert!(d.message.contains("外"), "{d:?}");
    }
}

#[test]
fn a_panel_area_includes_its_balloons() {
    let work = Work::new("area");
    let project = work.project();
    let source = page("", "[[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.5, 0.0]\ntext = \"はい\"\n");
    let a = arrange(&project, &project.parse_page(1, &source).unwrap()).unwrap();
    let (area, frame) = (a.area_of("p1").unwrap(), a.panels[0].shape.clip.bounds());
    let b = &a.balloons[0];
    assert!(area[1] < b.center[1] - b.radius[1] && area[3] > frame[3], "{area:?}");
    assert!(area[0] >= 0.0 && area[2] <= a.size[0]);
    assert!(a.area_of("p9").unwrap_err().to_string().contains("p1"));

    // 重ねたIDは、配置そのものを変えない
    let plain = compose(&project, &project.parse_page(1, &source).unwrap()).unwrap();
    let marked = scene(a, Guides { ids: true, ..Default::default() }).unwrap();
    let names = |s: &Scene| -> Vec<String> {
        s.items
            .iter()
            .filter_map(|i| if let Item::Glyphs { text, .. } = i { Some(text.clone()) } else { None })
            .collect()
    };
    assert_eq!(names(&marked)[..1], names(&plain)[..]);
    assert_eq!(names(&marked)[1..], ["p1", "b1"]);
}

/// 四角いコマ1つの上に、ページを基準にした題名を置く
fn titled(top: f32, rest: &str) -> String {
    page(
        "",
        &format!(
            "[[balloon]]\nid = \"t\"\npanel = \"page\"\nhorizontal = true\ntext = \"放課後のクリームソーダ\"\n{rest}"
        ),
    )
    .replace("[layout]", &format!("[layout]\ntop = {top}"))
}

#[test]
fn a_title_stands_above_the_panels() {
    let work = Work::new("title");
    assert_eq!(work.check(&titled(10.0, "shape = \"none\"\nat = [0.5, 0.05]\n")), []);
    assert_eq!(work.check(&titled(16.0, "shape = \"box\"\nat = [0.5, 0.06]\n")), []);
    // コマの枠にかかったとき。コマの中にすっかり入っているなら、そのままでよい
    work.only(Rule::TextAcrossPanel, &titled(0.0, "shape = \"none\"\nat = [0.5, 0.055]\n"));
    assert_eq!(work.check(&titled(0.0, "shape = \"none\"\nat = [0.5, 0.5]\n")), []);
    let d = work.fixed(Rule::OutOfPage, &titled(10.0, "shape = \"none\"\nat = [0.5, 0.01]\n"));
    assert_eq!(d.target, "page/t");
}

#[test]
fn a_header_title_stays_in_the_middle_of_the_space_above() {
    let work = Work::new("header");
    let source = |top: f32, rest: &str| {
        titled(top, &format!("shape = \"none\"\nat = [0.5, 0.5]\n{rest}")).replace("\"page\"", "\"header\"")
    };
    let project = work.project();
    for top in [0.0, 6.0, 20.0] {
        let page = project.parse_page(1, &source(top, "")).unwrap();
        let a = arrange(&project, &page).unwrap();
        assert_eq!(a.diagnostics, []);
        // 余白は、上が14mm、左右が13mm
        assert_eq!(a.balloons[0].center, [91.0, (14.0 + top) / 2.0]);
    }
    // 上へ寄せすぎても、直し方のとおりにすれば収まる
    work.fixed(Rule::OutOfPage, &source(10.0, "").replace("at = [0.5, 0.5]", "at = [0.5, 0.1]"));
    // 空きがなければ、置けない
    let none = Work { book: "schema = 1\n[page]\nmargin = { top = 0 }\n", root: work.root.clone() };
    let e = none.project().parse_page(1, &source(0.0, "")).unwrap_err().to_string();
    std::mem::forget(none);
    assert!(e.contains("top = "), "{e}");
}

#[test]
fn joined_balloons_are_one_shape() {
    let work = Work::new("joined");
    let two = |at: [f32; 2], rest: &str| {
        let first = balloon("b1", [0.6, 0.4], "tail_to = [0.75, 0.75]\ntext = \"ねえ、\\n聞いた?\"");
        page("", &(first + &balloon("b2", at, &format!("text = \"お店が\\nできたの\"\n{rest}"))))
    };
    let joined = "connect_to = \"b1\"";
    // 形どうしは重なっていてよい。文字が重なったときだけ知らせる
    work.fixed(Rule::BalloonOverlap, &two([0.48, 0.47], ""));
    for at in [[0.48, 0.47], [0.3, 0.6], [0.6, 0.6]] {
        assert_eq!(work.check(&two(at, joined)), [], "{at:?}");
    }
    let d = work.fixed(Rule::BalloonOverlap, &two([0.57, 0.42], joined));
    assert!(d.message.contains("文字が重なって"), "{d:?}");

    // 形は1つにまとめ、そのあとに2つの文字を描く
    let project = work.project();
    let draw = |source: &str| compose(&project, &project.parse_page(1, source).unwrap()).unwrap();
    let kinds = |scene: &Scene| -> Vec<String> {
        let kind = |i: &Item| match i {
            Item::Shapes { part, paths, .. } => format!("{part:?} {}", paths.len()),
            Item::Glyphs { part, .. } => format!("{part:?}"),
            Item::Image { .. } => String::new(),
        };
        scene.items.iter().map(kind).collect()
    };
    let drawn = kinds(&draw(&two([0.3, 0.6], joined)));
    // 本体が2つ、つなぎ目、しっぽ
    assert_eq!(drawn, ["Border 1", "Balloon(\"b1+b2\") 4", "Balloon(\"b1\")", "Balloon(\"b2\")"]);
}

#[test]
fn a_neck_must_not_hide_others() {
    let work = Work::new("neck").image(3000, 4404);
    let three = |panel: &str, middle: &str| {
        let first = balloon("b1", [0.5, 0.15], "text = \"ねえ\"");
        let last = balloon("b3", [0.5, 0.85], "connect_to = \"b1\"\ntext = \"ねえ\"");
        page(panel, &(first + middle + &last))
    };
    let d = work.fixed(Rule::TailCrossesBalloon, &three("", &balloon("b2", [0.5, 0.5], "text = \"なに\"")));
    assert_eq!(d.target, "p1/b3");
    let face = "image = \"a.png\"\nkeepout = [{ label = \"顔\", rect = [0.45, 0.45, 0.1, 0.1] }]";
    let d = work.fixed(Rule::CoversKeepout, &three(face, ""));
    assert!(d.message.contains("連結部分") && d.message.contains("「顔」"), "{d:?}");
}

#[test]
fn turned_text_is_checked_as_it_looks() {
    let work = Work::new("turned");
    let sfx = |at: &str, angle: f32| {
        let text = "id = \"s\"\npanel = \"p1\"\nshape = \"none\"\nfont_scale = 3\ntext = \"ドドドドドド\"";
        page("", &format!("[[balloon]]\n{text}\nat = {at}\nangle = {angle}\n"))
    };
    // 縦に長い文字は、左の端に寄せても入る。横に倒すと、コマの外に出る
    assert_eq!(work.check(&sfx("[0.1, 0.5]", 0.0)), []);
    assert!(work.check(&sfx("[0.1, 0.5]", 90.0)).iter().any(|d| d.rule == Rule::OutOfPage));
    work.fixed(Rule::TextAcrossPanel, &sfx("[0.22, 0.5]", 60.0));
    assert_eq!(work.check(&sfx("[0.5, 0.5]", -30.0)), []);
}

#[test]
fn long_sound_effects_can_be_made_smaller_to_fit() {
    let work = Work::new("shrink");
    let sfx = |at: &str, scale: f32| {
        // 段を2つにして、コマを紙より十分小さくする
        page(
            "[[panel]]\nid = \"p2\"\n",
            &format!(
                "[[balloon]]\nid = \"s\"\npanel = \"p1\"\nshape = \"none\"\nangle = -60\nfont_scale = {scale}\n\
                 horizontal = true\nat = {at}\ntext = \"シャカシャカシャカッ!!\"\n"
            ),
        )
        .replace("[\"p1\"] }]", "[\"p1\"] }, { height = 1, panels = [\"p2\"] }]")
    };
    let fixes = |d: &Diagnostic| -> Vec<Vec<String>> {
        let keys = |f: &Edit| match f {
            Edit::Set { values, .. } => values.keys().cloned().collect(),
            _ => vec![],
        };
        d.fixes.iter().map(keys).collect()
    };
    // 少しはみ出すだけなら、動かすか、その場で小さくする
    let d = work.fixed(Rule::TextAcrossPanel, &sfx("[0.5, 0.3]", 1.8));
    assert_eq!(fixes(&d), [vec!["at"], vec!["font_scale"]]);
    // どこへ動かしても入らないときは、小さくするしかない
    let d = work.fixed(Rule::TextAcrossPanel, &sfx("[0.5, 0.5]", 2.7));
    assert_eq!(fixes(&d), [vec!["font_scale"]]);
}

#[test]
fn page_numbers_sit_in_the_margin() {
    let mut work = Work::new("number");
    let place = |work: &Work, number: u32, source: &str| {
        let project = work.project();
        let a = arrange(&project, &project.parse_page(number, source).unwrap()).unwrap();
        a.number.map(|n| (n.text.line_texts.concat(), n.center, n.ink.color))
    };
    let plain = page("", "");
    assert!(place(&work, 1, &plain).is_none());
    work.book = "schema = 1\n[page]\npage_number = true\n";
    // 右から読む冊子では、1ページ目が左。番号は外側の下に来る
    let (first, second) = (place(&work, 1, &plain).unwrap(), place(&work, 2, &plain).unwrap());
    assert_eq!((first.0.as_str(), second.0.as_str()), ("1", "2"));
    assert!(first.1[0] < 20.0 && second.1[0] > 162.0 && first.1[1] > 243.0, "{first:?} {second:?}");
    assert_eq!(work.check(&plain), []);
    // 黒い紙では白い字になる。ページごとに消せる
    let night = plain.replace("[layout]", "[layout]\nbackground_color = \"#1e242c\"");
    assert_eq!(place(&work, 1, &night).unwrap().2, komagumi_core::scene::Color::WHITE);
    assert!(place(&work, 1, &plain.replace("[layout]", "[layout]\npage_number = false")).is_none());
    // 重なったフキダシを知らせる
    let d = work.fixed(Rule::BalloonOverlap, &page("", &balloon("b1", [0.02, 0.99], "text = \"はい\"")));
    assert!(d.message.contains("ページ番号"), "{d:?}");

    work.book = "schema = 1\n[page]\nfirst_side = \"right\"\npage_number = { start = 5, position = \"inner\" }\n";
    let first = place(&work, 1, &plain).unwrap();
    assert!(first.0 == "5" && first.1[0] < 20.0, "{first:?}");
    work.book = "schema = 1\n[page]\npage_number = { position = \"center\", style = \"normal\" }\n";
    assert_eq!(place(&work, 3, &plain).unwrap().1[0], 91.0);
}

#[test]
fn a_grid_and_keepouts_show_where_at_points() {
    let work = Work::new("grid").image(3000, 3000);
    let project = work.project();
    let panel = "image = \"a.png\"\nflip = true\nkeepout = [{ label = \"顔\", rect = [0.4, 0.4, 0.1, 0.1] }]";
    let source = page(panel, "");
    let a = arrange(&project, &project.parse_page(1, &source).unwrap()).unwrap();
    let (frame, face) = (a.panels[0].shape.frame.clone(), a.panels[0].keepout[0].1);
    let shown = show(&project, 1, &source).unwrap().panels[0].keepout[0].at;
    // `at` にそのまま書ける値になっている
    let [x, y] = frame.at([shown[0] as f32, shown[1] as f32]);
    assert!((x - face[0]).abs() < 2.0 && (y - face[1]).abs() < 2.0, "{shown:?} {face:?}");

    let count = a.panels.len();
    let grid = scene(a, Guides { grid: true, ..Default::default() }).unwrap();
    let names: Vec<_> = grid
        .items
        .iter()
        .filter_map(|i| if let Item::Glyphs { text, .. } = i { Some(text.as_str()) } else { None })
        .collect();
    assert_eq!(names.len(), 8 * count);
    assert!(names.contains(&".2") && names.contains(&".8"));
}

#[test]
fn focus_stopped() {
    let work = Work::new("focus").image(3000, 3000);
    work.fixed(Rule::FocusStopped, &page("image = \"a.png\"\nfocus = [0.1, 0.5]", ""));
}

#[test]
fn keepout_cut() {
    let work = Work::new("cut").image(3000, 3000);
    let keepout =
        |x: f32| page(&format!("image = \"a.png\"\nkeepout = [{{ label = \"手\", rect = [{x}, 0.4, 0.1, 0.1] }}]"), "");
    assert!(work.only(Rule::KeepoutCut, &keepout(0.1)).message.contains("手"));
    assert_eq!(work.check(&keepout(0.4)), []);
}

#[test]
fn covers_keepout() {
    let work = Work::new("cover").image(2000, 2936);
    let panel = "image = \"a.png\"\nkeepout = [{ label = \"顔\", rect = [0.4, 0.4, 0.2, 0.15] }]";
    for shape in ["ellipse", "box", "burst", "cloud"] {
        let rest = format!("shape = \"{shape}\"\ntext = \"あいう\\nえおか\"");
        let d = work.fixed(Rule::CoversKeepout, &page(panel, &balloon("b1", [0.5, 0.45], &rest)));
        assert!(d.message.contains("顔"), "{d:?}");
    }
    // しっぽの先が顔の端に届くのは普通のこと
    let tail = |tip: &str| page(panel, &balloon("b1", [0.8, 0.2], &format!("tail_to = {tip}\ntext = \"はい\"")));
    assert_eq!(work.check(&tail("[0.58, 0.43]")), []);
    // 真ん中まで入ると、鼻や目にかかる
    let d = work.fixed(Rule::CoversKeepout, &tail("[0.5, 0.47]"));
    assert_eq!(serde_json::to_value(&d.fixes).unwrap()[0]["tail_to"], "顔");
    // 別の人の顔を横切るときは、フキダシを動かす
    let d = work.fixed(Rule::CoversKeepout, &tail("[0.2, 0.75]"));
    assert!(d.fixes.iter().all(|f| serde_json::to_value(f).unwrap().get("at").is_some()), "{d:?}");
}

/// `b1` が `covers-keepout` になるページの、1つ目の直し方を使ったあとの様子
struct Fixed {
    /// 動かした距離（mm）
    moved: f32,
    /// それぞれの `keepout` を、少しでも隠すか
    touches: Vec<bool>,
    /// それぞれの `keepout` を隠す割合
    hidden: Vec<f32>,
}

impl Work {
    fn covered(&self, page: &str) -> ([f32; 2], Vec<bool>, Vec<f32>) {
        let project = self.project();
        let a = arrange(&project, &project.parse_page(1, page).unwrap()).unwrap();
        let b = &a.balloons[0];
        let body = flatten(&komagumi_core::balloon::body(b.form, b.center, b.radius).unwrap());
        let areas: Vec<_> = a.panels[0].keepout.iter().map(|k| k.1).collect();
        let touches = areas.iter().map(|&[l, t, r, b]| body.overlaps(&Polygon(vec![[l, t], [r, t], [r, b], [l, b]])));
        let hidden = areas.iter().map(|&[l, t, r, b]| {
            let spot = |from: f32, to: f32, i: usize| from + (to - from) * (i as f32 + 0.5) / 200.0;
            let dots = (0..200 * 200).filter(|i| body.contains([spot(l, r, i % 200), spot(t, b, i / 200)]));
            dots.count() as f32 / (200.0 * 200.0)
        });
        (b.center, touches.collect(), hidden.collect())
    }

    fn moved_off(&self, page: &str) -> Fixed {
        let d = self.fixed(Rule::CoversKeepout, page);
        let edited = apply_to_page(&self.project(), 1, page, &d.fixes[..1]).unwrap();
        let (from, ..) = self.covered(page);
        let (to, touches, hidden) = self.covered(&edited);
        Fixed { moved: (to[0] - from[0]).hypot(to[1] - from[1]), touches, hidden }
    }
}

#[test]
fn a_fix_moves_the_balloon_completely_off_a_face() {
    let work = Work::new("off").image(2000, 2936);
    let panel = "image = \"a.png\"\nkeepout = [{ label = \"顔\", rect = [0.4, 0.4, 0.2, 0.15] }]";
    for shape in ["ellipse", "box", "burst", "cloud"] {
        for at in [[0.5, 0.45], [0.58, 0.45], [0.45, 0.53], [0.42, 0.42]] {
            let rest = format!("shape = \"{shape}\"\ntext = \"あいう\\nえおか\"");
            let to = work.moved_off(&page(panel, &balloon("b1", at, &rest)));
            assert_eq!(to.touches, [false], "{shape} {at:?}: {:?}", to.hidden);
        }
    }
}

#[test]
fn a_fix_touches_a_face_only_when_no_place_is_free() {
    let work = Work::new("nowhere").image(2000, 2936);
    // ページのほとんどを見せたいので、どこに置いても「全体」には少しかかる
    let all = "{ label = \"全体\", rect = [0.02, 0.02, 0.96, 0.96] }";
    let panel = format!("image = \"a.png\"\nkeepout = [{{ label = \"顔\", rect = [0.4, 0.4, 0.2, 0.15] }}, {all}]");
    let words = "text = \"あいう\\nえおか\"";
    for at in [[0.03, 0.03], [0.97, 0.03], [0.03, 0.97], [0.97, 0.97], [0.5, 0.03]] {
        assert!(work.covered(&page(&panel, &balloon("b1", at, words))).1[1], "{at:?} なら空いている");
    }
    let to = work.moved_off(&page(&panel, &balloon("b1", [0.5, 0.45], words)));
    assert!(to.touches[1] && to.hidden.iter().all(|h| *h < 0.05), "{:?} {:?}", to.touches, to.hidden);
}

#[test]
fn a_fix_stays_near_when_a_free_place_is_far_away() {
    let work = Work::new("far").image(2000, 2936);
    let keepout = "{ label = \"顔\", rect = [0.4, 0.4, 0.2, 0.15] }, { label = \"体\", rect = [0.15, 0.15, 0.7, 0.7] }";
    let panel = format!("image = \"a.png\"\nkeepout = [{keepout}]");
    let words = "text = \"あいう\\nえおか\"";
    // 体の外まで行けば空いているが、遠い。顔から離れ、体に少しかかる所にする
    let free = work.covered(&page(&panel, &balloon("b1", [0.5, 0.06], words)));
    assert_eq!(free.1, [false, false]);
    let source = page(&panel, &balloon("b1", [0.5, 0.45], words));
    let to = work.moved_off(&source);
    assert!(to.touches[1] && to.hidden.iter().all(|h| *h < 0.05), "{:?} {:?}", to.touches, to.hidden);
    let far = free.0[1] - work.covered(&source).0[1];
    assert!(to.moved + 10.0 < far.abs(), "{} {far}", to.moved);
}

#[test]
fn a_tail_can_name_its_target() {
    let work = Work::new("named").image(2000, 2936);
    let panel = |x: f32| format!("image = \"a.png\"\nkeepout = [{{ label = \"顔\", rect = [{x}, 0.4, 0.2, 0.15] }}]");
    let named = |x: f32, at| page(&panel(x), &balloon("b1", at, "tail_to = \"顔\"\ntext = \"はい\""));
    let tip = |source: &str| {
        let project = work.project();
        arrange(&project, &project.parse_page(1, source).unwrap()).unwrap().balloons[0].tip.unwrap()
    };
    for at in [[0.8, 0.2], [0.15, 0.5], [0.5, 0.8], [0.5, 0.15]] {
        assert_eq!(work.check(&named(0.4, at)), [], "{at:?}");
    }
    // 顔が動けば、しっぽも付いていく
    assert!(tip(&named(0.4, [0.9, 0.2]))[0] > tip(&named(0.2, [0.9, 0.2]))[0] + 10.0);
    // 縁が顔に触れるくらい近くても、短いしっぽを描く
    assert_eq!(work.check(&named(0.4, [0.64, 0.48])), []);
    // 顔にかかるほど近いときは、フキダシを離すか、しっぽを消す
    let near = work.fixed(Rule::TailTarget, &named(0.4, [0.62, 0.48]));
    assert_eq!(near.fixes.len(), 2);

    let bare = page(
        &panel(0.4).replace("image = \"a.png\"", ""),
        &balloon("b1", [0.8, 0.2], "tail_to = \"顔\"\ntext = \"はい\""),
    );
    assert!(work.fixed(Rule::TailTarget, &bare).message.contains("画像がない"));
}

#[test]
fn balloons_that_touch() {
    let two = |a, b, first: &str, second: &str| {
        page(
            "",
            &(balloon("b1", a, &format!("{first}\ntext = \"はい\""))
                + &balloon("b2", b, &format!("{second}\ntext = \"いいえ\""))),
        )
    };
    let work = Work::new("touch");
    let sfx = "shape = \"none\"";
    let d = work.fixed(Rule::BalloonOverlap, &two([0.5, 0.5], [0.42, 0.52], "", ""));
    assert!(d.target == "p1/b2" && d.message.contains("p1/b1"), "{d:?}");
    // 楕円の外接する四角が重なるだけなら、離れて見える
    assert_eq!(work.check(&two([0.5, 0.5], [0.40, 0.60], "", "")), []);
    // 描き文字は、文字が隠れるときと、文字どうしが重なるときだけ
    work.fixed(Rule::BalloonOverlap, &two([0.5, 0.5], [0.47, 0.5], sfx, ""));
    work.fixed(Rule::BalloonOverlap, &two([0.5, 0.5], [0.5, 0.52], "", sfx));
    assert_eq!(work.check(&two([0.5, 0.5], [0.46, 0.5], "", sfx)), []);
}

#[test]
fn hidden_text_is_an_error() {
    let two = |a: &str, at: [f32; 2], b: &str| {
        page(
            "",
            &(balloon("b1", [0.5, 0.4], &format!("{a}\ntext = \"全部変える\""))
                + &balloon("b2", at, &format!("{b}\ntext = \"毎朝か\""))),
        )
    };
    let work = Work::new("hidden");
    let d = work.fixed(Rule::TextHidden, &two("", [0.5, 0.48], ""));
    assert!(d.severity == Severity::Error && d.target == "p1/b2" && d.message.contains("p1/b1"), "{d:?}");
    // 縁だけの重なりと、描き文字の一部を隠すのは、わざとのことがある
    work.fixed(Rule::BalloonOverlap, &two("", [0.5, 0.51], ""));
    work.fixed(Rule::BalloonOverlap, &two("shape = \"none\"", [0.5, 0.45], ""));
    // しっぽで隠れても読めない
    let tail = "tail_to = [0.8, 0.41]";
    let d = work.fixed(Rule::TextHidden, &two("", [0.2, 0.41], tail));
    assert!(d.message.contains("しっぽ"), "{d:?}");
}

#[test]
fn a_flipped_image_keeps_its_keepouts() {
    let work = Work::new("flip").image(3000, 3000);
    let two = |flip: bool| {
        let panel = format!(
            "image = \"a.png\"\nflip = {flip}\nkeepout = [{{ label = \"左\", rect = [0.25, 0.4, 0.1, 0.1] }}, \
             {{ label = \"右\", rect = [0.65, 0.4, 0.1, 0.1] }}]"
        );
        let say = |id, at, to| balloon(id, at, &format!("tail_to = \"{to}\"\ntext = \"はい\""));
        // 絵の左にいる人が先に話す
        page(&panel, &(say("b1", [0.85, 0.25], "左") + &say("b2", [0.15, 0.25], "右")))
    };
    // そのままではしっぽが絵の反対側へ伸び、反転すると、書いた位置を変えなくても隣の人を指す
    let project = work.project();
    let tips = |flip| {
        let a = arrange(&project, &project.parse_page(1, &two(flip)).unwrap()).unwrap();
        a.balloons.iter().map(|b| (b.tip.unwrap()[0] - b.center[0]).abs()).collect::<Vec<_>>()
    };
    assert!(tips(true).iter().zip(tips(false)).all(|(near, far)| near + 20.0 < far));
    assert_eq!(work.check(&two(true)), []);
}

#[test]
fn a_tail_across_another_balloon() {
    let two = |tail: &str, rest: &str, at: [f32; 2]| {
        let long = balloon("b1", [0.8, 0.3], &format!("{tail}\ntext = \"はい\""));
        let other = balloon("b2", at, &format!("{rest}\ntext = \"いいえ\""));
        [long.clone() + &other, other + &long].map(|b| page("", &b))
    };
    let work = Work::new("crossing");
    let across = "tail_to = [0.2, 0.3]";
    // 書く順がどちらでも、しっぽの持ち主に知らせる
    let [below, _] = two(across, "", [0.5, 0.3]);
    let d = work.fixed(Rule::TailCrossesBalloon, &below);
    assert!(d.target == "p1/b1" && d.message.contains("p1/b2") && d.fixes.len() == 2, "{d:?}");
    let [_, above] = two(across, "", [0.5, 0.3]);
    // しっぽが上に描かれると、文字まで隠れる
    assert!(work.check(&above).iter().any(|d| d.rule == Rule::TextHidden));
    // 考えごとの泡も同じ
    let cloud = format!("shape = \"cloud\"\n{across}");
    assert!(work.check(&two(&cloud, "", [0.5, 0.3])[0]).iter().any(|d| d.rule == Rule::TailCrossesBalloon));
    // 横切らないとき、しっぽがないとき
    for (tail, at) in [(across, [0.5, 0.5]), ("", [0.5, 0.3])] {
        assert_eq!(work.check(&two(tail, "", at)[0]), []);
    }
    // 描き文字は、しっぽが上に描かれて隠れるときだけ
    let [text_on_top, tail_on_top] = two(across, "shape = \"none\"", [0.5, 0.3]);
    assert_eq!(work.check(&text_on_top), []);
    work.fixed(Rule::TailCrossesBalloon, &tail_on_top);
}

#[test]
fn balloon_near_the_edge() {
    let work = Work::new("edge");
    for at in [[1.02, 0.5], [0.5, -0.01]] {
        let d = work.fixed(Rule::BalloonNearEdge, &page("", &balloon("b1", at, "shape = \"burst\"\ntext = \"はい\"")));
        assert_eq!(d.severity, Severity::Warning);
    }
}

#[test]
fn text_across_the_border() {
    let work = Work::new("across");
    let sfx = |x: f32| page("", &balloon("s1", [x, 0.5], "shape = \"none\"\ntext = \"ドン\""));
    work.fixed(Rule::TextAcrossPanel, &sfx(0.0));
    assert_eq!(work.check(&sfx(0.03)), []);
    // フキダシが枠からはみ出すのは普通のこと
    assert_eq!(work.check(&page("", &balloon("b1", [0.02, 0.5], "text = \"ドン\""))), []);
}

#[test]
fn a_balloon_can_be_kept_inside_its_frame() {
    let work = Work::new("clip").image(3000, 2200);
    let rows = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\"] }, { height = 1, panels = [\"p2\"] }]\n";
    let above =
        "[[panel]]\nid = \"p1\"\nimage = \"a.png\"\nkeepout = [{ label = \"顔\", rect = [0.4, 0.8, 0.2, 0.15] }]\n";
    let source = |rest: &str| {
        let b = balloon("b1", [0.5, 0.02], rest).replace("\"p1\"", "\"p2\"");
        format!("{rows}{above}[[panel]]\nid = \"p2\"\n{b}")
    };
    // 枠から出すと隣のコマの顔を隠すが、枠で切れば隠さない
    let wide = "size = [60, 50]\ntext = \"あ\"";
    let d = work.only(Rule::CoversKeepout, &source(wide));
    assert_eq!(d.target, "p2/b1");
    let low = |rest: &str| source(rest).replace("0.02]", "0.07]");
    let clipped = low(&format!("clip = true\n{wide}"));
    assert_eq!(work.check(&clipped), []);

    // 枠線を残して、形もしっぽも文字も同じ所で切る
    let project = work.project();
    let a = arrange(&project, &project.parse_page(1, &clipped).unwrap()).unwrap();
    let (frame, clip) = (a.panel("p2").unwrap().shape.frame.bounds(), a.balloons[0].clip.clone().unwrap());
    assert!((clip.bounds()[1] - frame[1] - 0.4).abs() < 0.01, "{clip:?} {frame:?}");
    let drawn = |source: &str| {
        let scene = compose(&project, &project.parse_page(1, source).unwrap()).unwrap();
        let cut = |i: &Item| match i {
            Item::Shapes { clip, .. } | Item::Glyphs { clip, .. } => clip.is_some(),
            Item::Image { .. } => false,
        };
        scene.items.iter().map(cut).collect::<Vec<_>>()
    };
    assert_eq!(drawn(&clipped), [false, false, true, true]);
    assert_eq!(drawn(&low(wide)), [false, false, false, false]);
    assert!(show(&project, 1, &clipped).unwrap().balloons[0].clip);

    // 文字まで切れたら読めないので、エラーにする
    let small = "text = \"もうだめ\"";
    let d = work.fixed(Rule::TextCut, &page("", &balloon("b1", [0.0, 0.5], &format!("clip = true\n{small}"))));
    assert!(d.severity == Severity::Error && d.fixes.len() == 2, "{d:?}");
    // 描き文字は、わざと切ることもある
    let sfx = page("", &balloon("s1", [0.0, 0.5], "clip = true\nshape = \"none\"\ntext = \"ドン\""));
    let d = work.fixed(Rule::TextAcrossPanel, &sfx);
    assert!(d.severity == Severity::Warning && d.message.contains("切れて"), "{d:?}");
}

#[test]
fn joined_balloons_are_kept_inside_together() {
    let work = Work::new("clip-joined");
    let two = |first: &str, second: &str| {
        let b1 = balloon("b1", [0.6, 0.4], &format!("{first}\ntext = \"ねえ\""));
        page("", &(b1 + &balloon("b2", [0.4, 0.5], &format!("{second}\nconnect_to = \"b1\"\ntext = \"うん\""))))
    };
    let project = work.project();
    let clips = |source: &str| {
        let a = arrange(&project, &project.parse_page(1, source).unwrap()).unwrap();
        a.balloons.iter().map(|b| b.clip.is_some()).collect::<Vec<_>>()
    };
    assert_eq!(clips(&two("clip = true", "")), [true, true]);
    assert_eq!(clips(&two("", "clip = true")), [false, false]);
    // 直し方は、切るかどうかを決めているほうに書く
    let cut = two("clip = true", "").replace("[0.4, 0.5]", "[0.0, 0.5]");
    let d = work.only(Rule::TextCut, &cut);
    let edited = apply_to_page(&project, 1, &cut, &[d.fixes.last().unwrap().clone()]).unwrap();
    assert!(d.target == "p1/b2" && !edited.contains("clip"), "{edited}");
    assert_eq!(work.check(&edited), []);
}

#[test]
fn reading_order() {
    let two = |a, b| page("", &(balloon("b1", a, "text = \"はい\"") + &balloon("b2", b, "text = \"いいえ\"")));
    let mut work = Work::new("order");
    for ok in [[0.3, 0.3], [0.8, 0.6], [0.3, 0.1]] {
        assert_eq!(work.check(&two([0.8, 0.3], ok)), [], "{ok:?}");
    }
    let d = work.fixed(Rule::ReadingOrder, &two([0.3, 0.3], [0.8, 0.3]));
    assert_eq!(d.target, "p1/b2");
    assert!(!d.hint.contains("flip"));
    work.fixed(Rule::ReadingOrder, &two([0.5, 0.7], [0.5, 0.2]));
    // 左から読む作品では逆になる
    work.book = "schema = 1\n[page]\ndirection = \"ltr\"\n";
    assert_eq!(work.check(&two([0.3, 0.3], [0.8, 0.3])), []);
    work.fixed(Rule::ReadingOrder, &two([0.8, 0.3], [0.3, 0.3]));
}

#[test]
fn inner_bleed() {
    let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\", \"p2\"] }]\n\
                  [[panel]]\nid = \"p1\"\nbleed = [\"top\", \"left\"]\n[[panel]]\nid = \"p2\"\n";
    Work::new("bleed").fixed(Rule::BleedInner, source);
}

#[test]
fn many_panels() {
    let page = |n: usize| {
        let row = |i: usize| format!("{{ height = 1, panels = [\"a{i}\", \"b{i}\"] }}");
        let panels = |i: usize| format!("[[panel]]\nid = \"a{i}\"\n[[panel]]\nid = \"b{i}\"\n");
        let rows: Vec<_> = (0..n).map(row).collect();
        format!("schema = 1\n[layout]\nrows = [{}]\n{}", rows.join(", "), (0..n).map(panels).collect::<String>())
    };
    let work = Work::new("many");
    assert_eq!(work.check(&page(4)), []);
    work.only(Rule::ManyPanels, &page(5));
}

#[test]
fn gap_order() {
    let page = |gutter: &str, top: &str| {
        format!(
            "schema = 1\n[layout]\n{gutter}\nrows = [{{ height = 1, panels = [\"p1\", \"p2\"]{top} }}, \
             {{ height = 1, panels = [\"p3\"] }}]\n[[panel]]\nid = \"p1\"\n[[panel]]\nid = \"p2\"\n[[panel]]\nid = \"p3\"\n"
        )
    };
    let work = Work::new("gaps");
    let d = work.fixed(Rule::GapOrder, &page("gutter = { rows = 3, panels = 6 }", ""));
    assert!(d.message.contains("1段目") && d.message.contains("6mm"), "{}", d.message);
    // 段ごとに決めた空白は、わざとかもしれないので、直し方は文だけで示す
    assert!(work.only(Rule::GapOrder, &page("", ", gap_between = [12]")).fixes.is_empty());
    // くっつけた段は、そのままでよい
    assert_eq!(work.check(&page("", ", gap_below = 0")), []);
}

#[test]
fn printing_finds_what_is_lost_in_the_binding() {
    let work = Work::new("binding");
    let printing = |number: u32, source: &str| {
        let project = work.project();
        arrange(&project, &project.parse_page(number, source).unwrap()).unwrap().for_print
    };
    let bled = page("bleed = [\"top\", \"left\", \"right\"]", "");
    // 右から読む本では、1ページ目は左に来るので、右をとじる
    for (number, edge, kept) in [(1, "右", "left"), (2, "左", "right")] {
        let found = printing(number, &bled);
        assert_eq!(found.iter().map(|d| d.rule).collect::<Vec<_>>(), [Rule::BleedBinding]);
        assert!(found[0].message.starts_with(edge), "{}", found[0].message);
        let edited = apply_to_page(&work.project(), 1, &bled, &found[0].fixes).unwrap();
        assert!(edited.contains(&format!("[\"top\", \"{kept}\"]")), "{edited}");
        assert_eq!(printing(number, &edited), []);
    }
    // ふだんの検査では出さない
    assert_eq!(work.check(&bled), []);

    // 余白のセリフ。紙の端に近いものは、いつものエラーだけにする
    let text = |at, rest: &str| page("bleed = [\"top\"]", &balloon("b1", at, &format!("{rest}\ntext = \"はい\"")));
    let near = text([0.5, -0.01], "");
    let found = printing(1, &near);
    assert_eq!(found.iter().map(|d| d.rule).collect::<Vec<_>>(), [Rule::TextInMargin], "{found:?}");
    let edited = apply_to_page(&work.project(), 1, &near, &found[0].fixes).unwrap();
    assert_eq!((printing(1, &edited), work.check(&edited)), (vec![], vec![]));
    assert_eq!(printing(1, &text([0.5, -0.05], "")), []);
    assert_eq!(printing(1, &text([0.5, -0.01], "shape = \"none\"")), []);
}

#[test]
fn printing_counts_the_pages() {
    let work = Work::new("count");
    std::fs::create_dir_all(work.root.join("pages")).unwrap();
    let source = page("", "");
    let counted = |number: u32| {
        let project = work.project();
        arrange(&project, &project.parse_page(number, &source).unwrap()).unwrap().for_print
    };
    for n in 1..=4 {
        std::fs::write(work.root.join(format!("pages/{n:03}.toml")), &source).unwrap();
        let found = counted(n);
        // 最後のページにだけ出す
        assert!(n == 1 || counted(n - 1).is_empty());
        match n {
            4 => assert_eq!(found, []),
            _ => assert!(found[0].rule == Rule::PageCount && found[0].hint.contains(&format!("あと{}ページ", 4 - n))),
        }
    }
}

#[test]
fn changed_fonts_are_reported_until_they_are_recorded_again() {
    use komagumi_core::lock::{LOCK_FILE, update};
    let work = Work::new("fonts");
    let source = page("", &balloon("b1", [0.5, 0.5], "text = \"はい\""));
    // 記録がなければ何も言わない
    assert_eq!(work.check(&source), []);
    assert!(update(&work.root, [("antique", "0000")], false).unwrap());
    let d = work.only(Rule::FontChanged, &source);
    assert_eq!(d.target, "fonts/antique");

    let fonts = arrange(&work.project(), &work.project().parse_page(1, &source).unwrap()).unwrap().fonts;
    let used = || fonts.list.iter().map(|f| (f.name.as_str(), f.hash()));
    // 普通の書き出しでは、古い記録を勝手に上書きしない
    assert!(!update(&work.root, used(), false).unwrap());
    work.only(Rule::FontChanged, &source);
    assert!(update(&work.root, used(), true).unwrap());
    assert_eq!(work.check(&source), []);

    std::fs::write(work.root.join(LOCK_FILE), "壊れた").unwrap();
    work.only(Rule::FontChanged, &source);
}

/// 上の段に顔のあるコマ、下の段に人物の飛び出すコマ
fn popping(cutout: &str) -> String {
    format!(
        "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}, {{ height = 1, panels = [\"p2\"] }}]\n\
         [[panel]]\nid = \"p1\"\nimage = \"a.png\"\nkeepout = [{{ label = \"顔\", rect = [0.4, 0.55, 0.2, 0.3] }}]\n\
         [[panel]]\nid = \"p2\"\n# 手前の人\ncutout = {{ image = \"c.png\", {cutout} }}\n"
    )
}

#[test]
fn a_figure_can_come_out_of_its_frame() {
    let work = Work::new("cutout").image(3000, 2200).figure("c.png", [2400, 3000], [600, 300, 1800, 2900]);
    let project = work.project();
    let placed = |source: &str| {
        let a = arrange(&project, &project.parse_page(1, source).unwrap()).unwrap();
        let p = a.panel("p2").unwrap();
        let c = p.cutout.as_ref().unwrap();
        (c.rect, c.clip.bounds(), p.shape.frame.bounds())
    };
    // 透明な余白を除いた人物の大きさと中心で置く
    let out = popping("edges = [\"top\"], at = [0.2, 0.4], height = 1.2");
    assert_eq!(work.check(&out), []);
    let (rect, clip, frame) = placed(&out);
    let (w, h) = (frame[2] - frame[0], frame[3] - frame[1]);
    assert!((rect[3] - rect[1] - h * 1.2).abs() < 0.1, "{rect:?} {frame:?}");
    assert!(((rect[0] + rect[2]) / 2.0 - frame[0] - w * 0.2).abs() < 0.1);
    assert!(clip[1] < 0.0 && rect[1] < frame[1]);
    // 閉じた辺では、枠線の内側で止まる
    assert!((frame[3] - 0.4 - clip[3]).abs() < 0.01, "{clip:?} {frame:?}");

    // 枠線、飛び出す絵の順に描く
    let scene = compose(&project, &project.parse_page(1, &out).unwrap()).unwrap();
    let order: Vec<_> = scene.items.iter().map(|i| matches!(i, Item::Image { cutout: true, .. })).collect();
    assert_eq!(order, [false, false, true]);

    // 隣のコマの顔を隠したら、飛び出すのをやめる案を出す
    let d = work.fixed(Rule::CoversKeepout, &popping("edges = [\"top\"], at = [0.5, 0.2], height = 1.2"));
    assert!(d.target == "p2" && d.message.contains("「p1」") && d.message.contains("「顔」"), "{d:?}");
}

#[test]
fn cutouts_that_look_wrong_are_reported() {
    let work = Work::new("cutout-wrong").image(3000, 2200).figure("c.png", [2400, 2400], [100, 300, 2300, 2300]);
    // 上へ出た所が、左の辺の延長で切れる
    let d = work.fixed(Rule::CutoutCut, &popping("edges = [\"top\"], at = [0.05, 0.4], height = 1.0"));
    assert!(d.message.contains("left"), "{d:?}");
    // 枠の中で切れるのは、普通のこと
    assert_eq!(work.check(&popping("at = [0.05, 0.4], height = 1.0")), []);
    work.fixed(Rule::LowResolution, &popping("height = 3.0"));
    let d = work.only(
        Rule::KeepoutCut,
        &popping("at = [0.5, 0.2], height = 0.8, keepout = [{ label = \"手\", rect = [0.4, 0.13, 0.2, 0.2] }]"),
    );
    assert!(d.message.contains("「手」"));

    // 切り抜いていない絵、読めない絵、作品の外の絵
    work.only(Rule::CutoutOpaque, &popping("edges = [\"top\"]").replace("c.png", "a.png"));
    work.only(Rule::ImageUnreadable, &popping("edges = [\"top\"]").replace("c.png", "no.png"));
    work.only(Rule::ImageUnreadable, &popping("edges = [\"top\"]").replace("c.png", "../c.png"));
}

#[test]
fn a_tail_reaches_a_face_outside_the_frame() {
    let work = Work::new("cutout-tail").image(3000, 2200).figure("c.png", [2400, 3000], [600, 300, 1800, 2900]);
    let face = "keepout = [{ label = \"少年\", rect = [0.35, 0.1, 0.3, 0.2] }]";
    let source = popping(&format!("edges = [\"top\"], at = [0.2, 0.3], height = 1.0, {face}"))
        + "[[balloon]]\nid = \"b1\"\npanel = \"p2\"\nat = [0.8, -0.1]\ntail_to = \"少年\"\ntext = \"やあ\"\n";
    assert_eq!(work.check(&source), []);
    let view = show(&work.project(), 1, &source).unwrap();
    let (tip, frame) = (view.balloons[0].tail_tip.unwrap(), view.panels[1].frame);
    assert!(tip[1] < frame[1], "枠の上まで伸びる: {tip:?} {frame:?}");
    let cutout = view.panels[1].cutout.as_ref().unwrap();
    assert!(cutout.at == [0.2, 0.3] && cutout.height == 1.0 && cutout.people.is_empty(), "{cutout:?}");
    // 顔をフキダシで隠したら、ほかの顔と同じように知らせる
    work.fixed(Rule::CoversKeepout, &source.replace("at = [0.8, -0.1]", "at = [0.25, 0.0]"));
}

#[test]
fn a_cutout_made_from_the_same_picture_lies_exactly_on_it() {
    let work = Work::new("cutout-same").image(3000, 2400).figure("c.png", [1500, 1200], [500, 100, 900, 1100]);
    let source = popping("edges = [\"top\"]")
        .replace("# 手前の人", "image = \"a.png\"\nfocus = [0.3, 0.6]\nzoom = 1.4\nflip = true");
    let project = work.project();
    let a = arrange(&project, &project.parse_page(1, &source).unwrap()).unwrap();
    let p = a.panel("p2").unwrap();
    let (image, cutout) = (p.image.as_ref().unwrap().1, p.cutout.as_ref().unwrap());
    for at in [[0.0, 0.0], [0.4, 0.7], [1.0, 1.0]] {
        let (a, b) = (image.to_page(at), cutout.fit.to_page(at));
        assert!((a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01, "{a:?} {b:?}");
    }
}

#[test]
fn a_line_without_english_is_reported_in_the_edition() {
    let work = Work::new("untranslated");
    let source = page("", &balloon("b1", [0.5, 0.3], "text = \"はい\""));
    assert_eq!(work.check(&source), [], "日本語版には出さない");
    let english = work.project().edition(Language::En).unwrap();
    let check = |source: &str| arrange(&english, &english.parse_page(1, source).unwrap()).unwrap().diagnostics;
    let found = check(&source);
    assert_eq!(found.iter().map(|d| (d.rule, d.target.as_str())).collect::<Vec<_>>(), [(Rule::Untranslated, "p1/b1")]);
    // 示した直し方のどちらでも直り、日本語版は変わらない
    for (key, value) in [("text", "Yes."), ("only", "ja")] {
        assert!(found[0].hint.contains(key), "{}", found[0].hint);
        let edit = Edit::Set { target: "b1".into(), values: [(key.to_owned(), value.into())].into_iter().collect() };
        let edited = apply_to_page(&english, 1, &source, &[edit]).unwrap();
        assert_eq!(check(&edited), [], "{edited}");
        assert_eq!(work.project().parse_page(1, &edited).unwrap().balloons[0].text, "はい");
    }

    // 位置の直し方も、英語版だけを動かす
    let source = page("", &balloon("b1", [0.5, 0.3], "text = \"はい\"\nen = { text = \"Yes.\", at = [-0.08, 0.3] }"));
    assert_eq!(work.check(&source), []);
    let found = check(&source);
    assert!(!found.is_empty() && !found[0].fixes.is_empty(), "{found:#?}");
    let edited = apply_to_page(&english, 1, &source, &found[0].fixes[..1]).unwrap();
    assert!(check(&edited).len() < found.len(), "{edited}");
    assert_eq!(work.project().parse_page(1, &edited).unwrap().balloons[0].at, [0.5, 0.3]);
}
