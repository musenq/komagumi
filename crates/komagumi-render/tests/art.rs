//! 絵がない段階のネームと、必要な絵の一覧。一覧どおりの絵を入れると、本当に足りるかを確かめる。

use std::path::PathBuf;

use komagumi_core::art::{Art, Arts, State, arts};
use komagumi_core::compose::{Guides, scene};
use komagumi_core::diagnostic::{Diagnostic, Rule};
use komagumi_core::edit::{Request, apply, apply_request, version};
use komagumi_core::manuscript::Language;
use komagumi_core::protect::set_locked;
use komagumi_core::scene::{Item, Part};
use komagumi_core::show::show;
use komagumi_core::{Project, arrange, history, scene::Scene};
use komagumi_render::export::{Export, Kind, export};
use komagumi_render::{Area, Options, print, render};
use serde_json::{Value, json};

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 斜めで断ち切りのコマ、縦長、四角、自由な形
const SHAPES: &str = r#"schema = 1
[layout]
rows = [
  { height = 2, panels = ["slant"], slant = 14 },
  { height = 3, panels = ["tall", { rows = [{ height = 1, panels = ["plain"] }, { height = 1, panels = ["under"] }] }], widths = [1, 2], lean = [8] },
]
[[panel]]
id = "slant"
art = "屋上"
bleed = ["top", "left"]
[[panel]]
id = "tall"
art = "全身"
[[panel]]
id = "plain"
art = "顔"
[[panel]]
id = "under"
art = "足もと"
flip = true
zoom = 1.3
[[panel]]
id = "free"
polygon = [[20, 150], [80, 160], [70, 220], [40, 190], [25, 215]]
art = "驚く目"
[[balloon]]
id = "b1"
panel = "slant"
at = [0.9, 0.3]
text = "わあ"
"#;
/// 見開きの左右（2が右、3が左）
const RIGHT: &str = r#"schema = 1
[layout]
rows = [{ height = 1, panels = ["a"] }, { height = 1, panels = ["b"] }]
[[panel]]
id = "a"
art = "街の全景"
bleed = ["top", "right"]
[[panel]]
id = "b"
[[balloon]]
id = "b1"
panel = "a"
at = [0.8, 0.3]
text = "右のセリフ"
"#;
const LEFT: &str = r#"schema = 1
[layout]
rows = [{ height = 1, panels = ["c"] }, { height = 1, panels = ["d"] }]
[[panel]]
id = "c"
continues = "a"
bleed = ["top", "left"]
[[panel]]
id = "d"
art = "見上げる顔"
[[balloon]]
id = "b1"
panel = "c"
at = [0.2, 0.6]
text = "左のセリフ"
"#;

fn work(name: &str, pages: &[&str]) -> Work {
    let root = std::env::temp_dir().join(format!("komagumi-art-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("pages")).unwrap();
    std::fs::write(root.join("komagumi.toml"), "schema = 1\n").unwrap();
    for (n, page) in (1..).zip(pages) {
        std::fs::write(root.join(format!("pages/{n:03}.toml")), page).unwrap();
    }
    Work(root)
}

impl Work {
    fn project(&self) -> Project {
        Project::open(&self.0).unwrap()
    }

    fn source(&self, page: u32) -> String {
        self.project().page_source(page).unwrap()
    }

    fn list(&self, pages: &[u32]) -> Arts {
        arts(&self.project(), pages, print::coarse).unwrap()
    }

    fn set(&self, page: u32, edits: Value) {
        let edits: Vec<_> = serde_json::from_value(edits).unwrap();
        std::fs::write(self.project().page_path(page), apply(&self.source(page), &edits).unwrap()).unwrap();
    }

    fn draw(&self, name: &str, [w, h]: [u32; 2]) {
        image::GrayImage::from_pixel(w, h, image::Luma([180])).save(self.0.join(name)).unwrap();
    }

    fn scene(&self, page: u32, guides: Guides) -> Scene {
        let project = self.project();
        scene(arrange(&project, &project.page(page).unwrap()).unwrap(), guides).unwrap()
    }

    /// `check` と、`printing` なら `check --print` の結果
    fn check(&self, page: u32, printing: bool) -> Vec<Diagnostic> {
        let mut scene = self.scene(page, Guides::default());
        if printing {
            print::check(&mut scene);
        }
        scene.diagnostics
    }
}

fn find<'a>(list: &'a Arts, panel: &str) -> &'a Art {
    list.arts.iter().find(|a| a.panel == panel).unwrap()
}

fn rules(found: &[Diagnostic], rule: Rule) -> Vec<&str> {
    found.iter().filter(|d| d.rule == rule).map(|d| d.target.as_str()).collect()
}

fn art_texts(scene: &Scene) -> Vec<&str> {
    let text = |i: &Item| matches!(i, Item::Glyphs { part: Part::Guide, .. });
    scene
        .items
        .iter()
        .filter(|i| text(i))
        .filter_map(|i| if let Item::Glyphs { text, .. } = i { Some(text.as_str()) } else { None })
        .collect()
}

#[test]
fn artwork_made_to_the_list_is_sharp_enough_and_barely_cut() {
    for (name, dpi) in [("color", 350.0), ("mono", 600.0)] {
        let work = work(name, &[SHAPES, RIGHT, LEFT]);
        let list = work.list(&[1, 2, 3]);
        assert!(list.problems.is_empty(), "{list:#?}");
        // 続きのコマは、絵の書いてあるコマと1つにまとまる
        let made: Vec<_> = list.arts.iter().map(|a| (a.page, a.panel.as_str())).collect();
        let first = ["slant", "tall", "plain", "under", "free"].map(|p| (1, p));
        assert_eq!(made, [&first[..], &[(2, "a"), (2, "b"), (3, "d")]].concat());
        for a in list.arts.iter().filter(|a| a.art.is_some()) {
            assert_eq!(a.state, State::Waiting);
            let size = if dpi == 350.0 { a.pixels.color_350dpi } else { a.pixels.mono_600dpi };
            let file = format!("{}-{}.png", a.page, a.panel);
            work.draw(&file, size);
            work.set(a.page, json!([{ "op": "set", "target": a.panel, "image": file }]));
        }
        let project = work.project();
        for page in [1, 2, 3] {
            let found = work.check(page, true);
            assert!(rules(&found, Rule::LowResolution).is_empty(), "{found:#?}");
            assert!(rules(&found, Rule::AwaitingArt).is_empty(), "{found:#?}");
            assert!(rules(&found, Rule::FocusStopped).is_empty(), "{found:#?}");
            let placed = arrange(&project, &project.page(page).unwrap()).unwrap();
            for (p, fit) in placed.panels.iter().filter_map(|p| Some((p, p.whole?))) {
                assert!(fit.dpi().round() >= dpi, "{} {}dpi", p.id, fit.dpi());
                // 大きすぎる絵も頼まない
                assert!(fit.dpi() < dpi * 1.01, "{} {}dpi", p.id, fit.dpi());
                // わざと寄ったコマのほかは、外接枠の外へ切れない
                let zoom = if p.id == "under" { 1.3 } else { 1.0 };
                for i in [0, 1] {
                    assert!(fit.view[i] * zoom / fit.image[i] > 0.995, "{} {fit:?}", p.id);
                }
            }
        }
        // 入れたあとは、大きさもフキダシの場所も変わらず、そろったことになる
        let after = work.list(&[1, 2, 3]);
        for (before, after) in list.arts.iter().zip(&after.arts) {
            let state = if before.art.is_some() { State::Ready } else { State::Unwritten };
            assert_eq!(after.state, state);
            assert_eq!((&before.pixels, &before.balloons), (&after.pixels, &after.balloons));
        }
    }
}

#[test]
fn the_list_shows_what_is_hidden_and_what_is_cut() {
    let work = work("areas", &[SHAPES, RIGHT, LEFT]);
    let list = work.list(&[1]);
    let near = |a: f64, b: f64| (a - b).abs() < 0.02;
    // 断ち切りは、仕上がりの外まで描いてもらう。見えるのは、その内側
    let slant = find(&list, "slant");
    let [l, t, w, h] = slant.visible.unwrap();
    assert!(l > 0.01 && t > 0.03 && near(l + w, 1.0) && near(t + h, 1.0), "{slant:#?}");
    assert!(slant.shape.len() == 4 && slant.size_mm[0] > 169.0, "{slant:#?}");
    assert_eq!(slant.lines[0].text, "わあ");
    // 一覧の範囲は、絵を入れたあとのフキダシの場所と同じ
    let balloon = &slant.balloons[0];
    assert_eq!((balloon.target.as_str(), slant.balloons.len()), ("slant/b1", 1));
    work.draw("a.png", slant.pixels.color_350dpi);
    work.set(1, json!([{ "op": "set", "target": "slant", "image": "a.png" }]));
    let project = work.project();
    let placed = arrange(&project, &project.page(1).unwrap()).unwrap();
    let on_page = placed.panels[0].whole.unwrap().rect_to_page(balloon.rect.map(|v| v as f32));
    let shown = placed.balloons[0].rect();
    assert!(on_page.iter().zip(shown).all(|(a, b)| (a - b).abs() < 0.3), "{on_page:?} {shown:?}");
    assert_eq!(find(&list, "free").shape.len(), 5);
    assert!(find(&list, "tall").aspect < 0.7);

    // 見開きは、片方だけを選んでも、両方のフキダシと綴じ目の入った1枚になる
    for pages in [&[2][..], &[3], &[3, 2, 2]] {
        let list = work.list(pages);
        let wide = find(&list, "a");
        assert_eq!(list.arts.iter().filter(|a| a.joined.is_some()).count(), 1);
        assert_eq!((wide.page, wide.joined.as_ref().unwrap().page), (2, 3));
        assert!(near(wide.fold.unwrap(), 0.5) && wide.aspect > 2.5, "{wide:#?}");
        let lines: Vec<_> = wide.lines.iter().map(|l| (l.page, l.text.as_str())).collect();
        assert_eq!(lines, [(None, "右のセリフ"), (Some(3), "左のセリフ")]);
        let places: Vec<_> = wide.balloons.iter().map(|b| b.rect[0]).collect();
        assert!(places.len() == 2 && places[0] > 0.8 && places[1] < 0.2, "{wide:#?}");
        assert!(wide.shape.is_empty(), "{wide:#?}");
    }
    // 片方のページだけが斜めでも、見えなくなる所が分かる
    std::fs::write(work.project().page_path(3), LEFT.replace("[\"c\"] }", "[\"c\"], slant = 20 }")).unwrap();
    let list = work.list(&[2]);
    assert!(!find(&list, "a").shape.is_empty(), "{list:#?}");
}

#[test]
fn every_state_is_told_apart() {
    let page = |panels: &str| {
        format!(
            "schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"w\", \"m\", \"b\"] }}, {{ height = 1, panels = [\"l\", \"r\", \"u\"] }}]\n{panels}"
        )
    };
    let panels: String = [
        ("w", "art = \"顔\""),
        ("m", "image = \"none.png\"\nart = \"手\""),
        ("b", "image = \"broken.png\""),
        ("l", "image = \"small.png\""),
        ("r", "image = \"big.png\"\nart = \"空\""),
        ("u", ""),
    ]
    .map(|(id, body)| format!("[[panel]]\nid = \"{id}\"\n{body}\n"))
    .concat();
    let work = work("states", &[&page(&panels), "schema = 1\nbad = 1\n"]);
    std::fs::write(work.0.join("broken.png"), "絵ではない").unwrap();
    work.draw("small.png", [500, 1000]);
    work.draw("big.png", [1400, 3200]);
    let list = work.list(&[1, 2]);
    let states: Vec<_> = list.arts.iter().map(|a| a.state).collect();
    let (waiting, missing, ready) = (State::Waiting, State::Missing, State::Ready);
    assert_eq!(states, [waiting, missing, missing, State::LowResolution, ready, State::Unwritten]);
    assert!(list.arts[3].image.as_ref().unwrap().dpi.unwrap() < 350.0);
    // 四角いコマには、切れる所がない
    assert!(list.arts.iter().all(|a| a.shape.is_empty() && a.visible.is_none()), "{list:#?}");
    // 読めないページは、ほかのページの一覧を止めない
    assert_eq!(list.problems.iter().map(|p| p.page).collect::<Vec<_>>(), [2]);
}

#[test]
fn descriptions_are_drawn_only_when_asked() {
    let work = work("drawn", &[SHAPES, RIGHT, LEFT]);
    let plain = work.scene(1, Guides::default());
    assert!(art_texts(&plain).is_empty());
    let marked = work.scene(1, Guides { art: true, ..Guides::default() });
    let texts = art_texts(&marked);
    assert_eq!(texts.len(), 5, "{texts:?}");
    assert!(texts[0].contains("slant") && texts[0].contains("屋上"), "{texts:?}");
    // IDを別に出すときは、二重に書かない
    let both = work.scene(1, Guides { art: true, ids: true, ..Guides::default() });
    assert!(art_texts(&both).iter().filter(|t| t.contains("slant")).count() == 1);
    // 続きのコマには、どこの続きかを書く
    let rest = work.scene(3, Guides { art: true, ..Guides::default() });
    assert!(art_texts(&rest)[0].contains("2ページの a の続き"));

    // 仕上がりは、`art` を消したものと同じ
    let strip = |s: &str| s.lines().filter(|l| !l.starts_with("art")).collect::<Vec<_>>().join("\n");
    let project = work.project();
    let bare = project.parse_page(1, &strip(SHAPES)).unwrap();
    let bare = scene(arrange(&project, &bare).unwrap(), Guides::default()).unwrap();
    let image = |scene: &Scene| {
        let drawn = render(scene, Options { dpi: 60.0, area: Area::Bleed }).unwrap();
        (scene.items.len(), drawn.jpeg(100).unwrap())
    };
    assert!(image(&plain) == image(&bare) && image(&plain) != image(&marked));
    assert_eq!(plain.diagnostics, bare.diagnostics);
}

#[test]
fn missing_artwork_is_told_only_when_finishing() {
    let work = work("finish", &[SHAPES, RIGHT, LEFT]);
    assert!(rules(&work.check(1, false), Rule::AwaitingArt).is_empty());
    let all = ["slant", "tall", "plain", "under", "free"];
    assert_eq!(rules(&work.check(1, true), Rule::AwaitingArt), all);
    // 見開きの絵は、書いてあるコマだけで知らせる。何も書いていないコマは知らせない
    assert_eq!(rules(&work.check(2, true), Rule::AwaitingArt), ["a"]);
    assert_eq!(rules(&work.check(3, true), Rule::AwaitingArt), ["d"]);

    let (project, out) = (work.project(), work.0.join("out"));
    let pdf = Export::new(Kind::Pdf { lossless: false }, out.clone());
    let done = export(&project, &[1, 2, 3], &pdf, |_| true).unwrap().unwrap();
    assert!(done.complete() && out.join("book.pdf").exists());
    let told = komagumi_render::export::awaiting(&done.pages);
    assert_eq!(told, [(1, "slant"), (1, "tall"), (1, "plain"), (1, "under"), (1, "free"), (2, "a"), (3, "d")]);

    // ネームは別のファイルで、知らせもない
    let (fonts, before) = (work.0.join("fonts.lock"), std::fs::read(out.join("book.pdf")).unwrap());
    let used = std::fs::read(&fonts).unwrap();
    let storyboard = Export { storyboard: true, ..pdf };
    let done = export(&project, &[1, 2, 3], &storyboard, |_| true).unwrap().unwrap();
    assert!(komagumi_render::export::awaiting(&done.pages).is_empty());
    assert_eq!(done.files, [out.join("storyboard.pdf")]);
    assert_eq!((std::fs::read(out.join("book.pdf")).unwrap(), std::fs::read(&fonts).unwrap()), (before, used));
    let wrong = Export { bleed: true, ..storyboard };
    assert!(export(&project, &[1], &wrong, |_| true).is_err());
}

#[test]
fn spreads_join_before_the_artwork_exists() {
    let work = work("spread", &["schema = 1\n", RIGHT, LEFT]);
    assert_eq!((work.check(2, false), work.check(3, false)), (vec![], vec![]));
    let project = work.project();
    let view = show(&project, 3, LEFT).unwrap();
    assert!(view.panels[0].joined.as_ref().unwrap().continues && view.panels[0].image.is_none());
    // 上下の辺の食い違いは、絵がなくても分かる
    let stepped = LEFT.replace("[\"c\"] }", "[\"c\"], slant = 20 }");
    std::fs::write(project.page_path(3), stepped).unwrap();
    assert_eq!(rules(&work.check(3, false), Rule::SpreadStep), ["c"]);
    // `art` も絵もなければ、今までと同じエラーになる
    std::fs::write(project.page_path(3), LEFT).unwrap();
    std::fs::write(project.page_path(2), RIGHT.replace("art = \"街の全景\"\n", "")).unwrap();
    let broken = work.check(3, false);
    assert_eq!(rules(&broken, Rule::SpreadBroken), ["c"]);
    assert_eq!(work.list(&[3]).problems[0].diagnostic.rule, Rule::SpreadBroken);
    // 続きのコマには書けない
    let both = LEFT.replace("continues = \"a\"", "continues = \"a\"\nart = \"街\"");
    assert!(project.parse_page(3, &both).unwrap_err().to_string().contains("art"));
}

#[test]
fn descriptions_are_edited_like_the_rest() {
    let work = work("edit", &[SHAPES]);
    let project = work.project();
    let request = |value: Value| Request {
        version: version(&work.source(1)),
        edits: serde_json::from_value(json!([{ "op": "set", "target": "plain", "art": value }])).unwrap(),
    };
    let before = work.source(1);
    apply_request(&project, 1, &request(json!("泣く顔")), false).unwrap();
    assert!(work.source(1).contains("art = \"泣く顔\""));
    let old = Request { version: version(&before), ..request(json!("古い")) };
    assert!(apply_request(&project, 1, &old, false).is_err());
    history::travel(&work.0, history::Target::Page(1), None, history::Step::Undo).unwrap();
    assert_eq!(work.source(1), before);
    // 空の内容は断り、`null` で消せる
    assert!(apply_request(&project, 1, &request(json!("  ")), false).unwrap_err().to_string().contains("art"));
    assert!(!apply_request(&project, 1, &request(Value::Null), true).unwrap().contains("art = \"顔\""));

    // 英語版でも同じ内容が見え、絵は共通なので、英語版からは変えられない
    let english = Project::open_as(&work.0, Some(Language::En)).unwrap();
    assert_eq!(arts(&english, &[1], print::coarse).unwrap().arts[2].art.as_deref(), Some("顔"));
    let refused = apply_request(&english, 1, &request(json!("x")), false).unwrap_err().to_string();
    assert!(refused.contains("plain"), "{refused}");

    set_locked(&project, 1, true).unwrap();
    assert!(apply_request(&project, 1, &request(json!("x")), false).is_err());
    assert_eq!(work.list(&[1]).arts.len(), 5, "ロック中でも一覧は読める");
}
