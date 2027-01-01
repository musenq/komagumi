//! 全ページのセリフの一覧、置き換え、台本の流し込みと、形に合わせた書体。

use std::path::PathBuf;

use komagumi_core::adjust::Sheet;
use komagumi_core::diagnostic::Rule;
use komagumi_core::edit::apply_to_page;
use komagumi_core::history::{self, Step, Target};
use komagumi_core::lines::{lines, replace};
use komagumi_core::manuscript::Language;
use komagumi_core::script::{assign, read};
use komagumi_core::starter;
use komagumi_core::{Project, arrange, show::show};

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BOOK: &str = r#"schema = 1
[styles.shout]
font = "gothic"
size = 28
shapes = ["burst", "flash"]
"#;
const PAGE: &str = r#"schema = 1
[layout]
rows = [{ height = 1, panels = ["p1", "p2"] }, { height = 1, panels = ["p3"] }]
[[panel]]
id = "p1"
keepout = [{ label = "太郎", rect = [0.1, 0.5, 0.2, 0.2] }, { label = "花子", rect = [0.7, 0.5, 0.2, 0.2] }]
[[panel]]
id = "p2"
[[panel]]
id = "p3"
[[balloon]] # 初めのセリフ
id = "b1"
panel = "p1"
at = [0.75, 0.2]
text = "太郎《たろう》、行くよ"
[[balloon]]
id = "b2"
panel = "p3"
at = [0.5, 0.5]
text = "セリフ"
"#;

fn work(name: &str) -> Work {
    let root = std::env::temp_dir().join(format!("komagumi-lines-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("pages")).unwrap();
    std::fs::write(root.join("komagumi.toml"), BOOK).unwrap();
    std::fs::write(root.join("pages/001.toml"), PAGE).unwrap();
    std::fs::write(root.join("pages/002.toml"), PAGE.replace("行くよ", "待って。\\n太郎!")).unwrap();
    Work(root)
}

impl Work {
    fn project(&self) -> Project {
        Project::open(&self.0).unwrap()
    }

    fn source(&self, page: u32) -> String {
        self.project().page_source(page).unwrap()
    }
}

#[test]
fn a_name_is_replaced_in_every_page() {
    let work = work("replace");
    let project = work.project();
    let found = lines(&project, &[1, 2], Some("太郎")).unwrap();
    assert_eq!(found.iter().map(|p| p.lines.len()).collect::<Vec<_>>(), [1, 1]);
    assert_eq!(found[0].lines[0].target, "p1/b1");
    assert_eq!(lines(&project, &[1, 2], None).unwrap()[1].lines.len(), 2);

    // 確かめるだけなら、書き換えない
    let plan = replace(&project, &[1, 2], "太郎", "次郎", true).unwrap();
    assert_eq!(plan.pages.iter().map(|r| r.changes[0].count).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(work.source(1), PAGE);
    let done = replace(&project, &[1, 2], "太郎", "次郎", false).unwrap();
    assert_eq!(done, plan);
    // コメントと、しっぽの相手の名前は変わらない
    assert_eq!(work.source(1), PAGE.replace("太郎《たろう》、", "次郎、"));
    assert_eq!(lines(&project, &[2], None).unwrap()[0].lines[0].text, "次郎、待って。\n次郎!");
    // どのページも、置き換える前に戻せる
    for r in &done.pages {
        history::travel(&work.0, Target::Page(r.page), Some(&r.version), Step::Undo).unwrap();
    }
    assert_eq!(work.source(1), PAGE);
    assert!(replace(&project, &[1, 2], "三郎", "", false).unwrap().pages.is_empty());
    assert!(replace(&project, &[1], "", "あ", false).is_err());

    // 読めないページがあれば、ほかのページも変えない
    std::fs::write(work.0.join("pages/002.toml"), "schema = 1\nx").unwrap();
    assert!(replace(&project, &[1, 2], "太郎", "次郎", false).is_err());
    assert_eq!(work.source(1), PAGE);
}

#[test]
fn a_script_is_poured_into_the_panels() {
    let work = work("pour");
    let project = work.project();
    let source = work.source(1);
    let page = project.page(1).unwrap();
    let script = read(
        "1コマ目\n花子「早く!」\n太郎「わかった」\n2コマ目\n太郎「着いた」\nSE「ドン」\n3コマ目\nN「翌日」",
        false,
    );
    let spots = assign(&script.lines, &[&page], false);
    let items: Vec<_> = script.lines.iter().zip(spots.iter().flatten()).collect();
    assert_eq!(items.len(), 5);
    let sheet = Sheet::new(&arrange(&project, &page).unwrap(), &page, &project.book.page, &source);
    let edits = sheet.pour(&project, &items).unwrap().unwrap();
    let edited = apply_to_page(&project, 1, &source, &edits).unwrap();
    let after = project.parse_page(1, &edited).unwrap();
    let of = |b: &komagumi_core::manuscript::Balloon| format!("{} {} {}", b.panel, b.shape.name(), b.text);
    assert_eq!(
        after.balloons.iter().map(of).collect::<Vec<_>>(),
        [
            "p1 ellipse 太郎《たろう》、行くよ",
            "p1 ellipse 早く!",
            "p1 ellipse わかった",
            "p2 ellipse 着いた",
            "p2 none ドン",
            "p3 box 翌日"
        ]
    );
    // 2人いるコマでは、話す人へしっぽを伸ばす
    assert_eq!(edited.matches("tail_to = \"花子\"").count(), 1);
    assert_eq!(edited.matches("tail_to = \"太郎\"").count(), 1);
    // 続けて足しても、重ならない
    let found = show(&project, 1, &edited).unwrap().diagnostics;
    assert!(found.iter().all(|d| d.rule != Rule::BalloonOverlap && d.rule != Rule::TextHidden), "{found:#?}");
}

#[test]
fn english_captions_come_first_and_lie_across() {
    let work = work("english");
    std::fs::write(work.0.join("komagumi.toml"), "schema = 1\nlanguage = \"en\"\n").unwrap();
    std::fs::write(work.0.join("pages/001.toml"), starter::page(Language::En)).unwrap();
    let (project, source) = (work.project(), work.source(1));
    let page = project.page(1).unwrap();
    let script = read(
        "PAGE ONE\nPanel 1\nMIA: Hi!\nPanel 2\nCAPTION: Ten minutes later...\nKEN (thinking): Not again.\nMIA: What?",
        false,
    );
    let spots = assign(&script.lines, &[&page], false);
    let items: Vec<_> = script.lines.iter().zip(spots.iter().flatten()).collect();
    let sheet = Sheet::new(&arrange(&project, &page).unwrap(), &page, &project.book.page, &source);
    let edited = apply_to_page(&project, 1, &source, &sheet.pour(&project, &items).unwrap().unwrap()).unwrap();
    let after = project.parse_page(1, &edited).unwrap();
    let [first, second] = [1, 2].map(|i| after.balloons[i].at);
    assert!(first[0] < second[0] && first[1] <= second[1], "{edited}");
    let found = show(&project, 1, &edited).unwrap().diagnostics;
    assert!(found.is_empty(), "{found:#?}\n{edited}");
}

#[test]
fn speeches_keep_clear_of_each_other_in_a_busy_panel() {
    let work = work("busy");
    let project = work.project();
    let source = work.source(1);
    let page = project.page(1).unwrap();
    for count in 1..=3 {
        let speech = "「ねえ、あれは何？」\n太郎（見えない……）\n「雨が降りそうだね」\n";
        let text: String = speech.lines().take(count).map(|l| format!("{l}\n")).collect();
        let script = read(&format!("2コマ目\n{text}3コマ目\n{text}"), false);
        let spots = assign(&script.lines, &[&page], false);
        let items: Vec<_> = script.lines.iter().zip(spots.iter().flatten()).collect();
        let sheet = Sheet::new(&arrange(&project, &page).unwrap(), &page, &project.book.page, &source);
        let edited = apply_to_page(&project, 1, &source, &sheet.pour(&project, &items).unwrap().unwrap()).unwrap();
        let found = show(&project, 1, &edited).unwrap().diagnostics;
        let wrong = [Rule::BalloonOverlap, Rule::TextHidden, Rule::ReadingOrder, Rule::OutOfPage];
        assert!(found.iter().all(|d| !wrong.contains(&d.rule)), "{count} {found:#?}\n{edited}");
    }
}

#[test]
fn a_style_is_chosen_by_the_shape() {
    let work = work("style");
    let project = work.project();
    let style = |more: &str| {
        let page = project.parse_page(1, &PAGE.replace("id = \"b2\"", &format!("id = \"b2\"\n{more}"))).unwrap();
        (page.balloons[1].style.clone(), page.balloons[1].style_by_shape)
    };
    assert_eq!(style(""), ("normal".into(), true));
    assert_eq!(style("shape = \"burst\""), ("shout".into(), true));
    assert_eq!(style("shape = \"burst\"\nstyle = \"normal\""), ("normal".into(), false));
    let twice = format!("{BOOK}[styles.loud]\nfont = \"gothic\"\nsize = 30\nshapes = [\"flash\"]\n");
    let error = komagumi_core::manuscript::parse_book(&twice, "b").unwrap_err().to_string();
    assert!(error.contains("loud") && error.contains("shout") && error.contains("flash"), "{error}");
}
