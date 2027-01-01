//! 画面とメッセージの文に、日本語と英語がそろっているかを調べる。日本語だけの文が増えると失敗する。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 表示する文がないので、調べないファイル。言葉を選ぶ仕組みと、日本語の文字そのものを扱うもの
const SKIPPED: [&str; 4] = [
    "komagumi-core/src/latin.rs",
    "komagumi-core/src/locale.rs",
    "komagumi-core/src/script.rs",
    "komagumi-core/src/text.rs",
];

struct Text {
    line: usize,
    body: String,
    /// `tr!` か `trf!` の、何番目の文か
    spoken: Option<usize>,
    /// 日本語のままにすると決めた文
    kept: bool,
}

fn japanese(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{3001}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ff01}'..='\u{ff5e}'))
}

/// コメントとテストを除いた文字列
fn texts(source: &str) -> Vec<Text> {
    let end = source.find("#[cfg(test)]\nmod tests").unwrap_or(source.len());
    let code = &source[..end];
    let (mut at, mut found) = (0, Vec::<Text>::new());
    // 直前の文字列の終わりと、`tr!` の中で何番目か
    let mut last = (0, None::<usize>);
    while let Some(c) = code[at..].chars().next() {
        let rest = &code[at..];
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if let Some(raw) = rest.strip_prefix("r#\"") {
            let length = raw.find("\"#").expect("文字列が閉じていない");
            let line = code[..at].matches('\n').count() + 1;
            found.push(Text { line, body: raw[..length].to_owned(), spoken: None, kept: kept(&code[..at]) });
            at += length + 5;
        } else if c == '\'' {
            // 文字リテラルは読み飛ばす。ライフタイムなら、印だけを飛ばす
            let mut inner = rest.chars().skip(1);
            let first = inner.next();
            at += match (first, inner.next()) {
                (Some('\\'), _) => 3 + rest[3..].find('\'').unwrap_or(0),
                (Some(c), Some('\'')) => 2 + c.len_utf8(),
                _ => 1,
            };
        } else if c == '"' {
            let mut skip = false;
            let length = rest[1..].find(|c| {
                let close = c == '"' && !skip;
                skip = c == '\\' && !skip;
                close
            });
            let close = at + 1 + length.expect("文字列が閉じていない");
            let before = code[..at].trim_end();
            let spoken = if before.ends_with("tr!(") || before.ends_with("trf!(") {
                Some(0)
            } else {
                last.1.filter(|n| *n == 0 && code[last.0..at].trim() == ",").map(|n| n + 1)
            };
            found.push(Text {
                line: code[..at].matches('\n').count() + 1,
                body: code[at + 1..close].to_owned(),
                spoken,
                kept: kept(&code[..at]),
            });
            at = close + 1;
            last = (at, spoken);
        } else {
            at += c.len_utf8();
        }
    }
    found
}

/// 埋め込む値の名前。`{name:.1}` なら `name`、名前がなければ何番目か
fn values(text: &str) -> BTreeSet<String> {
    let plain = text.replace("{{", "").replace("}}", "");
    let names = plain.split('{').skip(1).filter_map(|t| t.split(['}', ':']).next());
    let mut count = 0..;
    names.map(|n| if n.is_empty() { count.next().unwrap().to_string() } else { n.to_owned() }).collect()
}

/// `// 訳さない：理由` と書いた行から、その文が終わるまで
fn kept(code: &str) -> bool {
    code.rfind("// 訳さない").is_some_and(|from| !code[from..].contains(";\n"))
}

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn every_text_has_both_languages() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = vec![];
    for name in ["komagumi-core", "komagumi-render", "komagumi-cli", "komagumi-editor"] {
        sources(&crates.join(name).join("src"), &mut files);
    }
    files.sort();
    let mut problems = vec![];
    for path in files {
        let name = path.strip_prefix(crates).unwrap().to_str().unwrap().replace('\\', "/");
        let source = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        // testing.rs は、テストだけで使う
        if SKIPPED.contains(&name.as_str()) || name.ends_with("testing.rs") {
            continue;
        }
        let mut before = String::new();
        for text in texts(&source) {
            let place = format!("{name}:{}", text.line);
            match text.spoken {
                Some(0) => before = text.body,
                Some(_) => {
                    // 《》 や「」は、台本やルビの書き方として出てくる
                    if text.body.contains(|c| matches!(c, 'ぁ'..='ヿ' | '一'..='鿿') && c != '・') {
                        problems.push(format!("{place}: 英語の文に日本語があります: {}", text.body));
                    }
                    // 画面の書体は日本語用で、これらは全角の幅になる
                    if text.body.contains(['…', '“', '”', '‘', '’', '—']) {
                        problems.push(format!("{place}: 英語の文では ... と \" と ' を使ってください: {}", text.body));
                    }
                    if values(&text.body) != values(&before) {
                        problems.push(format!("{place}: 埋め込む値が日本語の文と違います: {}", text.body));
                    }
                }
                None if japanese(&text.body) && !text.kept => {
                    problems.push(format!("{place}: 英語がありません: {}", text.body));
                }
                None => {}
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn missing_english_is_noticed() {
    let found =
        texts("// \"注\"\nlet a = ['\"', 'あ']; f(tr!(\"一\", \"one\"), \"二\\\"\"); trf!(\"{n:.1}件\", \"{n}\", n)");
    let seen: Vec<_> = found.iter().map(|t| (t.line, t.body.as_str(), t.spoken)).collect();
    assert_eq!(
        seen,
        [(2, "一", Some(0)), (2, "one", Some(1)), (2, "二\\\"", None), (2, "{n:.1}件", Some(0)), (2, "{n}", Some(1))]
    );
    assert_eq!(values("{1}、{0}"), values("{} {}"));
    let found = texts("// 訳さない：例\nlet a = [\n\"一\", r#\"二\"三\"#];\nlet b = \"四\";");
    let seen: Vec<_> = found.iter().map(|t| (t.body.as_str(), t.kept)).collect();
    assert_eq!(seen, [("一", true), ("二\"三", true), ("四", false)]);
    assert_eq!(values("{{a}} {n:.1} {}"), BTreeSet::from(["0".into(), "n".into()]));
}

/// 英語で動かしたときの、標準出力とエラー
fn said(dir: &Path, args: &[&str]) -> String {
    let done = Command::new(env!("CARGO_BIN_EXE_komagumi"))
        .args(args)
        .current_dir(dir)
        .env("KOMAGUMI_LANG", "en")
        .output()
        .unwrap();
    [done.stdout, done.stderr].map(|b| String::from_utf8(b).unwrap()).concat()
}

/// ヘルプの文は属性に書くので、説明のコメントのまま残っていても、ここで見つかる
#[test]
fn help_and_answers_are_in_english() {
    let root = std::env::temp_dir().join(format!("komagumi-cli-english-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let help = said(&root, &["--help"]);
    let list = help.split("Commands:\n").nth(1).unwrap().split("\n\n").next().unwrap();
    let commands: Vec<_> = list.lines().filter_map(|l| l.split_whitespace().next()).collect();
    assert!(commands.contains(&"render") && commands.len() > 15, "{commands:?}");
    for command in commands.iter().filter(|c| **c != "help") {
        let help = said(&root, &[command, "--help"]);
        assert!(help.contains("Usage:") && !japanese(&help), "{help}");
    }
    assert!(!japanese(&help), "{help}");

    // 原稿の項目の説明と、書き方の説明。書き方には、ルビのような日本語の例だけが残る
    for kind in ["page", "book"] {
        let schema = said(&root, &["schema", kind]);
        assert!(schema.contains("description") && !japanese(&schema.replace("《》", "")), "{schema}");
    }
    let guide = said(&root, &["format"]);
    assert!(guide.starts_with("# komagumi manuscript format"), "{guide}");
    let examples = ["text = \"", "｜", "《", "「、」"];
    for line in guide.lines().filter(|line| japanese(line)) {
        assert!(examples.iter().any(|e| line.contains(e)), "{line}");
    }

    // 言葉を省くと、画面と同じ英語の作品になる
    assert!(said(&root, &["new", "."]).starts_with("Created a project"));
    for args in [
        &["show", "1"][..],
        &["lines"],
        &["replace", "dialogue", "words"],
        &["undo"],
        &["redo"],
        &["add"],
        &["move", "2", "1"],
        &["undo", "pages"],
        &["history"],
        &["protect", "1"],
        &["remove", "1"],
        &["check", "--print"],
        &["export", "--format", "png", "--output", "a.png"],
        &["render", "9"],
    ] {
        let text = said(&root, args);
        assert!(!text.is_empty() && !japanese(&text), "{args:?}: {text}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_language_chosen_in_the_editor_is_used() {
    let root = std::env::temp_dir().join(format!("komagumi-cli-language-{}", std::process::id()));
    // 設定のファイルを置く場所は、OSで違う
    let mac = cfg!(target_os = "macos");
    let folder = if mac { root.join("Library/Application Support/komagumi") } else { root.join("komagumi") };
    std::fs::create_dir_all(&folder).unwrap();
    let speaks_japanese = |given: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_komagumi"));
        command.arg("--help").env_remove("KOMAGUMI_LANG");
        for name in ["APPDATA", "XDG_CONFIG_HOME", "HOME"] {
            command.env(name, &root);
        }
        command.envs(given.map(|language| ("KOMAGUMI_LANG", language)));
        japanese(&String::from_utf8(command.output().unwrap().stdout).unwrap())
    };
    for (code, expected) in [("ja", true), ("en", false)] {
        std::fs::write(folder.join("settings.toml"), format!("language = \"{code}\"\n")).unwrap();
        assert_eq!(speaks_japanese(None), expected, "{code}");
        // 環境変数を優先する
        assert!(speaks_japanese(Some("ja")) && !speaks_japanese(Some("en")));
    }
    std::fs::remove_dir_all(&root).unwrap();
}

/// 日本語の文書だけに項目を足して、英語版に足し忘れることを防ぐ
#[test]
fn documents_have_the_same_parts_in_both_languages() {
    /// 見出し、表の行、箇条書き、コードの並び
    fn parts(text: &str) -> Vec<&'static str> {
        let mut code = false;
        let part = |line: &str| {
            let line = line.trim_start();
            if line.starts_with("```") {
                code = !code;
                return Some("```");
            }
            if code {
                return None;
            }
            let number = line.split_once(". ").is_some_and(|(n, _)| n.parse::<u32>().is_ok());
            let marks = ["# ", "## ", "### ", "#### ", "| ", "- "];
            if number { Some("1. ") } else { marks.into_iter().find(|mark| line.starts_with(mark)) }
        };
        text.lines().filter_map(part).collect()
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (ja, en) in [
        ("crates/komagumi-core/src/format.md", "crates/komagumi-core/src/format.en.md"),
        ("docs/manual.md", "docs/manual.en.md"),
    ] {
        let [a, b] = [ja, en].map(|file| std::fs::read_to_string(root.join(file)).unwrap());
        assert_eq!(parts(&a), parts(&b), "{ja} と {en} の構成が違います。片方だけに足した項目がないか確かめてください");
    }
}
