//! 英語化の進み具合を調べる。`cargo test -p komagumi-cli --test english -- --nocapture` で、残りの数を表示する。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 英語化を終えたファイル。終えたら足す。ここにあるファイルに、日本語だけの文が増えると失敗する
const FINISHED: [&str; 5] = [
    "komagumi-editor/src/app/edition.rs",
    "komagumi-editor/src/app/pages.rs",
    "komagumi-editor/src/app/protect.rs",
    "komagumi-editor/src/app/tools.rs",
    "komagumi-editor/src/look.rs",
];

/// 日本語のままでよい文字列
const KEPT: [&str; 1] = ["/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc"];

struct Text {
    line: usize,
    body: String,
    /// `tr!` か `trf!` の、何番目の文か
    spoken: Option<usize>,
}

fn japanese(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{3001}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ff01}'..='\u{ff5e}'))
}

/// コメントとテストを除いた文字列
fn texts(source: &str) -> Vec<Text> {
    let end = source.find("#[cfg(test)]\nmod ").unwrap_or(source.len());
    let code = &source[..end];
    let (mut at, mut found) = (0, Vec::<Text>::new());
    // 直前の文字列の終わりと、`tr!` の中で何番目か
    let mut last = (0, None::<usize>);
    while let Some(c) = code[at..].chars().next() {
        let rest = &code[at..];
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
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
            });
            at = close + 1;
            last = (at, spoken);
        } else {
            at += c.len_utf8();
        }
    }
    found
}

/// 埋め込む値の名前。`{name:.1}` なら `name`
fn values(text: &str) -> BTreeSet<&str> {
    let plain = text.split("{{").flat_map(|t| t.split("}}"));
    plain.flat_map(|t| t.split('{').skip(1)).filter_map(|t| t.split(['}', ':']).next()).collect()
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
fn finished_files_have_both_languages() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = vec![];
    for name in ["komagumi-core", "komagumi-render", "komagumi-cli", "komagumi-editor"] {
        sources(&crates.join(name).join("src"), &mut files);
    }
    files.sort();
    let (mut problems, mut finished, mut all) = (vec![], 0, 0);
    for path in files {
        let name = path.strip_prefix(crates).unwrap().to_str().unwrap().replace('\\', "/");
        let source = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        // 言葉を選ぶ仕組みそのもの
        if name.ends_with("locale.rs") {
            continue;
        }
        let (mut left, mut before) = (vec![], String::new());
        for text in texts(&source) {
            let place = format!("{name}:{}", text.line);
            match text.spoken {
                Some(0) => (finished, before) = (finished + 1, text.body),
                Some(_) => {
                    if japanese(&text.body) {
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
                None if japanese(&text.body) && !KEPT.contains(&text.body.as_str()) => {
                    left.push(format!("{place}: 英語がありません: {}", text.body));
                }
                None => {}
            }
        }
        all += left.len();
        if FINISHED.contains(&name.as_str()) {
            problems.extend(left);
        } else if !left.is_empty() {
            println!("残り {:>4}  {name}", left.len());
        }
    }
    println!("英語あり {finished}、残り {all}");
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
    assert_eq!(values("{{a}} {n:.1} {}"), BTreeSet::from(["", "n"]));
}
