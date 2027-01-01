//! 画面の言葉を英語にしたとき、日本語が混ざらないこと。文がそろっているかは `komagumi-cli` の `english.rs` が調べる。

use std::path::PathBuf;

use komagumi_core::edit::{Edit, Request, apply_request};
use komagumi_core::history::{self, Step, Target};
use komagumi_core::locale::Here;
use komagumi_core::manuscript::{Language, parse_book, parse_page};
use komagumi_core::{Project, arrange, starter, templates};

struct Work(PathBuf);

impl Work {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("komagumi-english-{name}-{}", std::process::id())))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn is_english(text: &str) -> bool {
    !text.contains(|c| matches!(c, '\u{3000}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ff01}'..='\u{ff5e}'))
}

#[test]
fn errors_speak_english() {
    let _here = Here::speak(Language::En);
    let book = parse_book("schema = 1\n[styles.normal]\nfont = \"antique\"\nsize = 20\n", "komagumi.toml").unwrap();
    let page = |rest: &str| {
        let source = format!("schema = 1\n[layout]\nrows = [{{ height = 1, panels = [\"p1\"] }}]\n{rest}");
        parse_page(&source, "001.toml", &book).unwrap_err().to_string()
    };
    let balloon = |rest: &str| {
        page(&format!(
            "[[panel]]\nid = \"p1\"\n[[balloon]]\nid = \"b1\"\npanel = \"p1\"\nat = [0.5, 0.5]\ntext = \"Hi\"\n{rest}"
        ))
    };
    let settings = |rest: &str| parse_book(&format!("schema = 1\n{rest}"), "komagumi.toml").unwrap_err().to_string();
    // 後の3つは、ライブラリに渡す文が型に書いてあり、表示するときに英語へ入れ替えるもの
    for (message, part) in [
        (page(""), "layout.rows, row 1: panel \"p1\" has no matching [[panel]] entry"),
        (balloon("style = \"loud\""), "Balloon \"b1\": style \"loud\" not found (available styles: normal)"),
        (balloon("tail_to = \"face\""), "tail_to keepout \"face\" in \"p1\" not found (no keepout defined)"),
        (balloon("tail_to = 3"), "tail_to must be [x, y] coordinates"),
        (settings("[page]\npage_number = 3"), "page_number must be true or"),
        (settings("[styles.a]\nfont = \"antique\"\nsize = 20\ncolor = 3"), "color must be # followed by 6 hex digits"),
    ] {
        assert!(message.contains(part) && is_english(&message), "{message}");
    }
}

#[test]
fn a_new_project_and_its_history_speak_english() {
    let _here = Here::speak(Language::En);
    let work = Work::new("new");
    starter::create(&work.0, None, Language::En).unwrap();
    for name in ["komagumi.toml", "AGENTS.md", "pages/001.toml"] {
        let text = std::fs::read_to_string(work.0.join(name)).unwrap();
        assert!(is_english(&text) && !text.contains("{authors}"), "{text}");
    }
    assert!(
        starter::create(&work.0, None, Language::En).unwrap_err().to_string().starts_with("A project already exists")
    );

    let project = Project::open(&work.0).unwrap();
    let edit = |rest: &str| serde_json::from_str::<Edit>(rest).unwrap();
    let edits = vec![edit(r#"{ "op": "set", "target": "b1", "text": "Hello", "size": [3, 3] }"#)];
    let version = komagumi_core::edit::version(&project.page_source(1).unwrap());
    apply_request(&project, 1, &Request { version, edits }, false).unwrap();
    let list = history::list(&work.0, Some(Target::Page(1)));
    assert!(
        list.iter().any(|e| e.note == "Update text, size on b1" || e.note == "Update size, text on b1"),
        "{list:?}"
    );
    assert!(list.iter().all(|e| is_english(&e.note) && e.ago == "just now"), "{list:?}");

    // 一覧や検査の1行も、英語の句読点で書く
    let page = project.page(1).unwrap();
    let found = arrange(&project, &page).unwrap().diagnostics;
    assert!(!found.is_empty());
    for d in found {
        assert!(is_english(&d.to_string()) && d.to_string().contains(&format!("{}. {}", d.message, d.hint)), "{d}");
    }
    let e = history::travel(&work.0, Target::Page(1), None, Step::Redo).unwrap_err().to_string();
    assert_eq!(e, "Nothing to redo for page 1");
}

#[test]
fn layout_templates_have_english_names() {
    let names = || templates::all().iter().map(|t| t.name).collect::<Vec<_>>();
    let japanese = names();
    let _here = Here::speak(Language::En);
    let english = names();
    assert_eq!(japanese.len(), english.len());
    assert!(english.iter().all(|n| is_english(n)), "{english:?}");
    // 名前が変わっても、コマの数に合うひな形を選べる
    assert!(templates::new_page(3).unwrap().contains("slant = 8"));
}
