//! 日本語の作品の英語版。英語版を直しても日本語版が変わらないことと、その逆を確かめる。

use std::path::PathBuf;

use komagumi_core::adjust::Sheet;
use komagumi_core::diagnostic::Rule;
use komagumi_core::edit::{Edit, Request, apply_request, version};
use komagumi_core::edit_book::{BookEdit, apply_book_request};
use komagumi_core::lines::{lines, replace};
use komagumi_core::manuscript::{Language, TailTo};
use komagumi_core::script::{assign, read};
use komagumi_core::show::show;
use komagumi_core::{Page, Project, arrange};
use serde_json::{Value, json};

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BOOK: &str = r##"schema = 1
title = "メロンパン"

[styles.normal]
font = "antique"
size = 20

[styles.shout]
font = "gothic"
size = 30
color = "#aa0000"
shapes = ["burst"]
"##;

const PAGE: &str = r#"schema = 1

[layout]
rows = [{ height = 1, panels = ["p1", "p2"] }]
chapter = "第1話"

[[panel]]
id = "p1"

[[panel]]
id = "p2"

[[balloon]]
id = "b1"
panel = "p1"
at = [0.6, 0.3]
size = [30, 50]
tail_to = [0.4, 0.7]
text = "おいしい!"   # 一言目

[[balloon]]
id = "b2"
panel = "p2"
at = [0.5, 0.3]
shape = "burst"
text = "雨だ!"
"#;

fn work(name: &str) -> Work {
    let root = std::env::temp_dir().join(format!("komagumi-edition-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("pages")).unwrap();
    std::fs::write(root.join("komagumi.toml"), BOOK).unwrap();
    std::fs::write(root.join("pages/001.toml"), PAGE).unwrap();
    Work(root)
}

impl Work {
    fn open(&self, edition: Option<Language>) -> Project {
        Project::open_as(&self.0, edition).unwrap()
    }

    fn source(&self) -> String {
        self.open(None).page_source(1).unwrap()
    }

    fn page(&self, edition: Option<Language>) -> Page {
        self.open(edition).page(1).unwrap()
    }

    fn edit(&self, edition: Option<Language>, edits: Value) -> Result<String, String> {
        let edits: Vec<Edit> = serde_json::from_value(edits).unwrap();
        let request = Request { version: version(&self.source()), edits };
        apply_request(&self.open(edition), 1, &request, false).map_err(|e| e.to_string())
    }

    /// 日本語版の組み上がり
    fn japanese(&self) -> String {
        let view = show(&self.open(None), 1, &self.source()).unwrap();
        let mut view = serde_json::to_value(view).unwrap();
        ["version", "unseen"].iter().for_each(|key| _ = view.as_object_mut().unwrap().remove(*key));
        view.to_string()
    }
}

const EN: Option<Language> = Some(Language::En);

#[test]
fn a_translation_leaves_the_original_alone() {
    let work = work("translate");
    let before = work.japanese();
    let source =
        work.edit(EN, json!([{ "op": "set", "target": "b1", "text": "So good!", "at": [0.5, 0.25] }])).unwrap();
    assert!(
        source.contains("text = \"おいしい!\"   # 一言目\nen = { text = \"So good!\", at = [0.5, 0.25] }"),
        "{source}"
    );
    assert_eq!(work.japanese(), before);

    let project = work.open(EN);
    let page = work.page(EN);
    let b = &page.balloons[0];
    assert_eq!((b.text.as_str(), b.original.as_deref(), b.at), ("So good!", Some("おいしい!"), [0.5, 0.25]));
    // 縦長のセリフに合わせた大きさは使わず、しっぽは共通
    assert!(b.horizontal && b.size.is_none() && matches!(b.tail_to, Some(TailTo::At(_))));
    let placed = arrange(&project, &page).unwrap();
    assert_eq!(placed.balloons[0].text.line_texts.join(" "), "SO GOOD!");
    // まだ訳していないものは、日本語のまま縦書きで出して、知らせる
    let waiting: Vec<_> = placed.diagnostics.iter().map(|d| (d.rule, d.target.as_str())).collect();
    assert_eq!(waiting, [(Rule::Untranslated, "p2/b2")]);
    assert!(!page.balloons[1].horizontal && page.balloons[1].words().is_empty());
    // 左右の向きは、コマ割りと同じく日本語版のまま
    assert_eq!(project.book.page.direction, work.open(None).book.page.direction);
}

#[test]
fn clearing_a_value_in_the_translation_does_not_touch_the_original() {
    let work = work("clear");
    let before = work.japanese();
    work.edit(EN, json!([{ "op": "set", "target": "b1", "text": "Yum!", "tail_to": null, "size": [40, 20] }])).unwrap();
    assert!(work.page(EN).balloons[0].tail_to.is_none());
    work.edit(EN, json!([{ "op": "set", "target": "b1", "size": null }])).unwrap();
    let b = &work.page(EN).balloons[0];
    assert!(b.size.is_none() && b.tail_to.is_none() && b.text == "Yum!", "{}", work.source());
    // 日本語版の側から en を書いても、ほかの項目は消えない
    work.edit(None, json!([{ "op": "set", "target": "b1", "en": { "at": [0.4, 0.4] } }])).unwrap();
    let b = &work.page(EN).balloons[0];
    assert!(b.at == [0.4, 0.4] && b.text == "Yum!", "{}", work.source());
    assert_eq!(work.japanese(), before);
}

#[test]
fn balloons_can_belong_to_one_edition() {
    let work = work("only");
    let before = work.japanese();
    // 英語版で消したものは、日本語版に残る
    work.edit(EN, json!([{ "op": "remove", "target": "b2" }])).unwrap();
    let added = json!([{ "op": "add", "balloon":
        { "id": "b3", "panel": "p2", "at": [0.5, 0.7], "text": "It's raining!" } }]);
    work.edit(EN, added).unwrap();
    assert_eq!(work.japanese(), before);
    let ids = |page: &Page| page.balloons.iter().map(|b| b.id.clone()).collect::<Vec<_>>();
    assert_eq!(
        (ids(&work.page(None)), ids(&work.page(EN))),
        (vec!["b1".into(), "b2".into()], vec!["b1".into(), "b3".into()])
    );
    // 英語版だけのものは、直すのも消すのも、そのまま効く
    work.edit(EN, json!([{ "op": "set", "target": "b3", "text": "Rain!" }])).unwrap();
    assert!(work.source().contains("text = \"Rain!\"\nonly = \"en\""), "{}", work.source());
    // 見えていないフキダシの名前も、もう使っているとみなす
    let (project, page) = (work.open(None), work.page(None));
    let sheet = Sheet::new(&arrange(&project, &page).unwrap(), &page, &project.book.page, &work.source());
    assert!(sheet.rename("b1", "b3").is_err());
    assert_ne!(sheet.add_balloon("p1", "x").unwrap().id, "b3");
    // コマを消すと、英語版だけのフキダシも一緒に消える
    work.edit(None, json!([
        { "op": "remove", "target": "b2" }, { "op": "set", "target": "layout", "rows": [{ "height": 1, "panels": ["p1"] }] },
        { "op": "remove", "target": "p2" }
    ])).unwrap();
    assert_eq!(ids(&work.page(EN)), ["b1"]);
}

#[test]
fn the_art_is_changed_only_in_the_original() {
    let work = work("shared");
    for edit in [
        json!({ "op": "set", "target": "p1", "zoom": 1.5 }),
        json!({ "op": "set", "target": "layout", "top": 10 }),
        json!({ "op": "add", "panel": { "id": "p9" } }),
        json!({ "op": "remove", "target": "p1" }),
    ] {
        let refused = work.edit(EN, json!([edit])).unwrap_err();
        assert!(refused.contains("日本語版と共通"), "{refused}");
    }
    assert_eq!(work.source(), PAGE);
    work.edit(EN, json!([{ "op": "set", "target": "layout", "chapter": "Chapter 1" }])).unwrap();
    assert_eq!(work.page(EN).layout.chapter.as_deref(), Some("Chapter 1"));
    assert_eq!(work.page(None).layout.chapter.as_deref(), Some("第1話"));
}

#[test]
fn names_changed_in_the_original_are_followed() {
    let work = work("follow");
    work.edit(
        EN,
        json!([
            { "op": "set", "target": "b1", "text": "Yum!", "connect_to": "b2" },
            { "op": "set", "target": "b2", "text": "Rain!", "at": [0.2, 0.2] },
        ]),
    )
    .unwrap();
    work.edit(None, json!([{ "op": "set", "target": "b2", "id": "rain" }])).unwrap();
    assert_eq!(work.page(EN).balloons[0].connect_to.as_deref(), Some("rain"));
    // 別のコマに移すと、英語版の位置は決め直しになる
    work.edit(None, json!([{ "op": "set", "target": "rain", "panel": "p1", "at": [0.3, 0.8] }])).unwrap();
    assert_eq!(work.page(EN).balloons[1].at, [0.3, 0.8]);
    work.edit(None, json!([{ "op": "remove", "target": "rain" }])).unwrap();
    assert_eq!(work.page(EN).balloons[0].connect_to, None);
    // 英語版だけが読めなくなる編集は断る
    let wrong = work.edit(None, json!([{ "op": "set", "target": "b1", "en": { "style": "none" } }])).unwrap_err();
    assert!(wrong.contains("英語版が読めなくなります"), "{wrong}");
}

#[test]
fn styles_follow_the_original_until_they_are_written() {
    let work = work("styles");
    let normal = |p: &Project, name: &str| (p.book.styles[name].font.clone(), p.book.styles[name].size);
    let project = work.open(EN);
    assert_eq!(
        (normal(&project, "normal"), normal(&project, "shout")),
        (("comic".into(), 14.0), ("bangers".into(), 21.0))
    );
    assert_eq!(project.book.styles["shout"].color, work.open(None).book.styles["shout"].color);
    assert!(!work.open(None).book.has_edition());

    let change = |edits: Value| {
        let source = std::fs::read_to_string(work.0.join("komagumi.toml")).unwrap();
        let edits: Vec<BookEdit> = serde_json::from_value(edits).unwrap();
        apply_book_request(&work.0, &Request { version: version(&source), edits }, false).map_err(|e| e.to_string())
    };
    let out = change(json!([
        { "op": "set", "target": "en", "title": "Melon Bread" },
        { "op": "set", "target": "en.styles.normal", "size": 15 },
    ]))
    .unwrap();
    assert!(out.ends_with("\n[en]\ntitle = \"Melon Bread\"\n\n[en.styles.normal]\nsize = 15\n"), "{out}");
    let (en, ja) = (work.open(EN), work.open(None));
    assert_eq!((en.book.title.as_str(), ja.book.title.as_str()), ("Melon Bread", "メロンパン"));
    assert_eq!((normal(&en, "normal").1, normal(&ja, "normal").1), (15.0, 20.0));
    assert!(en.out().ends_with("out/en") && ja.out().ends_with("out"));
    assert!(change(json!([{ "op": "set", "target": "en", "page": {} }])).unwrap_err().contains("共通"));
    assert!(change(json!([{ "op": "set", "target": "en.styles.nothing", "size": 9 }])).is_err());
    change(json!([{ "op": "remove", "target": "en" }])).unwrap();
    assert_eq!(std::fs::read_to_string(work.0.join("komagumi.toml")).unwrap(), BOOK);
}

#[test]
fn lines_are_listed_with_the_original_and_poured_from_a_script() {
    let work = work("lines");
    let before = work.japanese();
    let found = lines(&work.open(EN), &[1], None).unwrap();
    let pairs = |found: &[komagumi_core::lines::PageLines]| {
        found[0].lines.iter().map(|l| (l.text.clone(), l.original.clone().unwrap_or_default())).collect::<Vec<_>>()
    };
    assert_eq!(pairs(&found), [("".into(), "おいしい!".into()), ("".into(), "雨だ!".into())]);
    // 英語の台本は、訳していないフキダシに、順に入る
    let (project, page) = (work.open(EN), work.page(EN));
    let script = read("PAGE ONE\nPanel 1\nMIA: So good!\nPanel 2\nKEN: Rain!", false);
    let spots = assign(&script.lines, &[&page], false);
    let items: Vec<_> = script.lines.iter().zip(spots.iter().flatten()).collect();
    assert_eq!(items.iter().filter_map(|i| i.1.balloon.as_deref()).collect::<Vec<_>>(), ["b1", "b2"]);
    let sheet = Sheet::new(&arrange(&project, &page).unwrap(), &page, &project.book.page, &work.source());
    let edits = sheet.pour(&project, &items).unwrap().unwrap();
    work.edit(EN, serde_json::to_value(edits).unwrap()).unwrap();
    assert!(arrange(&project, &work.page(EN)).unwrap().diagnostics.iter().all(|d| d.rule != Rule::Untranslated));
    // 置き換えは、読んでいる版だけに効く
    replace(&project, &[1], "Rain", "Snow", false).unwrap();
    replace(&project, &[1], "雨", "雪", false).unwrap();
    assert_eq!(pairs(&lines(&project, &[1], None).unwrap())[1], ("Snow!".into(), "雨だ!".into()));
    assert_eq!(work.japanese(), before);
}

#[test]
fn an_english_comic_has_no_other_edition() {
    let work = work("none");
    std::fs::write(work.0.join("komagumi.toml"), "schema = 1\nlanguage = \"en\"\n").unwrap();
    std::fs::write(work.0.join("pages/001.toml"), "schema = 1\n").unwrap();
    assert!(Project::open_as(&work.0, EN).unwrap().book.edited().is_none());
    assert!(Project::open_as(&work.0, Some(Language::Ja)).is_err());
    std::fs::write(work.0.join("komagumi.toml"), "schema = 1\nlanguage = \"en\"\n[en]\n").unwrap();
    assert!(Project::open(&work.0).is_err());
}
