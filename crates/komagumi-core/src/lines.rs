//! 全ページのセリフの一覧と、検索、置き換え。ルビと改行をまたいで探す。

use std::collections::BTreeSet;
use std::ops::Range;

use serde::Serialize;

use crate::edit::{ApplyError, Edit, Request, apply_request, error, version};
use crate::latin::is_wide;
use crate::protect::is_locked;
use crate::text::{emphasized, split_ruby};
use crate::{Page, Project, Result};

/// 1ページのセリフ。書いてある順（読む順）
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageLines {
    pub page: u32,
    /// `komagumi apply` に渡す版
    pub version: String,
    /// 編集ロック中
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    /// `p1/b1` の形
    pub target: String,
    pub shape: &'static str,
    pub style: String,
    /// セリフ。英語版で読んでいて、まだ訳していなければ空
    pub text: String,
    /// 英語版で読んだときの、もとの日本語のセリフ。英語版だけのフキダシにはない
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
}

/// ページのセリフを読む。`query` があれば、それを含むものだけ
pub fn lines(project: &Project, pages: &[u32], query: Option<&str>) -> Result<Vec<PageLines>> {
    let read = |n: &u32| {
        let source = project.page_source(*n)?;
        let page = project.parse_page(*n, &source)?;
        let found = page.balloons.iter().filter(|b| {
            let texts = || [Some(b.words()), b.original.as_deref()].into_iter().flatten();
            query.is_none_or(|q| texts().any(|text| !find(text, q).is_empty()))
        });
        let lines = found.map(|b| Line {
            target: format!("{}/{}", b.panel, b.id),
            shape: b.shape.name(),
            style: b.style.clone(),
            text: b.words().into(),
            original: b.original.clone(),
        });
        Ok(PageLines { page: *n, version: version(&source), locked: page.locked, lines: lines.collect() })
    };
    pages.iter().map(read).collect()
}

/// 見えている1字と、原稿の中の位置
struct Letter {
    c: char,
    at: Range<usize>,
    /// ルビの付いた語の番号
    word: Option<usize>,
}

/// 改行が、語の間の空白の代わりになるか。英語の文では、行の終わりに空白を書かない
fn spaces(before: Option<char>, after: Option<char>) -> bool {
    let latin = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace() && !is_wide(c) && c != '…' && c != '―');
    latin(before) && latin(after)
}

/// 原稿のセリフから、ルビの読みと強調の印と改行を除いた文字と、ルビの付いた語の範囲（記号と読みも含む）
fn letters(text: &str) -> (Vec<Letter>, Vec<Range<usize>>) {
    let (mut letters, mut words, mut start) = (Vec::<Letter>::new(), vec![], 0);
    let marks = emphasized(text);
    for line in text.split('\n') {
        let mut at = start;
        if spaces(text[..start].trim_end_matches('\n').chars().next_back(), line.chars().next()) {
            letters.push(Letter { c: ' ', at: start - 1..start, word: None });
        }
        for piece in split_ruby(line) {
            let word = piece.ruby.as_ref().map(|_| words.len());
            let head = at;
            if word.is_some() && text[at..].starts_with('｜') {
                at += '｜'.len_utf8();
            }
            for c in piece.text.chars() {
                if !marks.iter().flatten().any(|m| m.contains(&at)) {
                    letters.push(Letter { c, at: at..at + c.len_utf8(), word });
                }
                at += c.len_utf8();
            }
            if let Some(ruby) = piece.ruby {
                at += '《'.len_utf8() + ruby.len() + '》'.len_utf8();
                words.push(head..at);
            }
        }
        start += line.len() + 1;
    }
    (letters, words)
}

/// セリフの中で `query` のある範囲。ルビの付いた語が全部入るときは、読みも範囲に入れる
pub fn find(text: &str, query: &str) -> Vec<Range<usize>> {
    let mut wanted: Vec<char> = vec![];
    for line in query.lines() {
        if spaces(wanted.last().copied(), line.chars().next()) {
            wanted.push(' ');
        }
        wanted.extend(line.chars());
    }
    if wanted.is_empty() {
        return vec![];
    }
    let (letters, words) = letters(text);
    let marks = emphasized(text);
    let (mut found, mut i) = (vec![], 0);
    while i + wanted.len() <= letters.len() {
        let here = &letters[i..i + wanted.len()];
        if !here.iter().map(|l| l.c).eq(wanted.iter().copied()) {
            i += 1;
            continue;
        }
        let mut range = here[0].at.start..here[here.len() - 1].at.end;
        for (n, word) in words.iter().enumerate() {
            let of = |l: &&Letter| l.word == Some(n);
            if here.iter().any(|l| l.word == Some(n))
                && here.iter().filter(of).count() == letters.iter().filter(of).count()
            {
                range = range.start.min(word.start)..range.end.max(word.end);
            }
        }
        // 強調した所が全部入るときは、印も範囲に入れる
        for [open, close] in &marks {
            if range.start <= open.end && close.start <= range.end {
                range = range.start.min(open.start)..range.end.max(close.end);
            }
        }
        found.push(range);
        i += wanted.len();
    }
    if found.is_empty() {
        // 読みや、ルビの記号を探しているとき
        found = text.match_indices(query).map(|(at, s)| at..at + s.len()).collect();
    }
    found
}

/// `query` を全部 `to` に置き換えたセリフと、置き換えた数。なければ `None`
pub fn replaced(text: &str, query: &str, to: &str) -> Option<(String, usize)> {
    let found = find(text, query);
    let marks = emphasized(text);
    let (mut out, mut at) = (String::new(), 0);
    for range in &found {
        out.push_str(&text[at..range.start]);
        // 強調した所の途中から始まるか、途中で終わるときは、残る側の強調を保つ
        let inside = |mark: &Range<usize>| range.start <= mark.start && mark.end <= range.end;
        let cut = marks.iter().map(|[open, close]| [inside(open), inside(close)]);
        let cut: Vec<_> = cut.filter(|[open, close]| open != close).collect();
        if cut.iter().any(|[_, close]| *close) {
            out.push_str("**");
        }
        out.push_str(to);
        if cut.iter().any(|[open, _]| *open) {
            out.push_str("**");
        }
        at = range.end;
    }
    out.push_str(&text[at..]);
    (!found.is_empty()).then_some((out, found.len()))
}

/// 置き換えるフキダシ
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    pub target: String,
    pub before: String,
    pub after: String,
    /// 置き換えた数
    pub count: usize,
}

/// 1ページの置き換え
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Replaced {
    pub page: u32,
    /// 置き換えたあとの版
    pub version: String,
    pub changes: Vec<Change>,
}

/// 全ページの置き換えの結果
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Done {
    pub pages: Vec<Replaced>,
    /// 言葉はあったが、編集ロック中なので変えなかったページ
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<u32>,
}

/// ページの中で置き換えるものと、その編集
pub fn replacing(page: &Page, query: &str, to: &str) -> (Vec<Change>, Vec<Edit>) {
    let found = page.balloons.iter().filter_map(|b| {
        let (after, count) = replaced(b.words(), query, to).filter(|(after, _)| *after != b.text)?;
        let values = [("text".to_owned(), after.as_str().into())].into_iter().collect();
        let edit = Edit::Set { target: b.id.clone(), values };
        Some((Change { target: format!("{}/{}", b.panel, b.id), before: b.text.clone(), after, count }, edit))
    });
    found.unzip()
}

/// 全ページのセリフで `query` を `to` に置き換えて保存する。読めないページがあれば、何も変えない。
/// 編集ロック中のページは飛ばす
pub fn replace(
    project: &Project,
    pages: &[u32],
    query: &str,
    to: &str,
    dry_run: bool,
) -> std::result::Result<Done, ApplyError> {
    if query.chars().all(|c| matches!(c, '\n' | '\r')) {
        return Err(error(tr!("検索する文字列が空です", "The text to search for is empty")).into());
    }
    let (mut plans, mut locked) = (vec![], vec![]);
    for n in &pages.iter().copied().collect::<BTreeSet<_>>() {
        let source = project.page_source(*n)?;
        let (changes, edits) = replacing(&project.parse_page(*n, &source)?, query, to);
        if !edits.is_empty() && is_locked(&source) {
            locked.push(*n);
        } else if !edits.is_empty() {
            let request = Request { version: version(&source), edits };
            // 保存を始める前に、全部のページで確かめる
            apply_request(project, *n, &request, true)?;
            plans.push((*n, changes, request));
        }
    }
    let mut done: Vec<Replaced> = vec![];
    for (page, changes, request) in plans {
        let source = apply_request(project, page, &request, dry_run).map_err(|e| {
            let before = done.iter().map(|d| d.page.to_string()).collect::<Vec<_>>().join(tr!("、", ", "));
            let before = if before.is_empty() {
                tr!("どのページも変更していません", "No pages were changed").into()
            } else {
                trf!("{before}ページは置換しました", "These pages were already replaced: {before}")
            };
            ApplyError::from(error(trf!(
                "{page}ページを置換できません: {e}\n{before}。残りのページは、もう一度置換を実行すると続行できます",
                "Cannot replace text on page {page}: {e}\n{before}. Run the replacement again to continue with the remaining pages"
            )))
        })?;
        done.push(Replaced { page, version: version(&source), changes });
    }
    Ok(Done { pages: done, locked })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_across_ruby_and_line_breaks() {
        let all =
            |text: &str, query: &str| find(text, query).into_iter().map(|r| text[r].to_owned()).collect::<Vec<_>>();
        assert_eq!(all("あの｜漢字《かんじ》だ", "漢字"), ["｜漢字《かんじ》"]);
        assert_eq!(all("あの漢字《かんじ》だ", "の漢字だ"), ["の漢字《かんじ》だ"]);
        // 語の途中までなら、読みは残す
        assert_eq!(all("漢字《かんじ》", "漢"), ["漢"]);
        assert_eq!(all("おは\nよう、おはよう", "おはよう"), ["おは\nよう", "おはよう"]);
        assert_eq!(all("漢字《かんじ》", "かんじ"), ["かんじ"]);
        assert_eq!(all("ああああ", "ああ"), ["ああ", "ああ"]);
        assert!(all("あ", "").is_empty() && all("", "あ").is_empty() && all("あ", "い").is_empty());
        assert!(all("壊れた《ルビ", "ルビ").len() == 1);
    }

    #[test]
    fn names_are_replaced_with_their_reading() {
        let swap = |text: &str, query: &str, to: &str| replaced(text, query, to).map(|r| r.0);
        assert_eq!(swap("太郎《たろう》と太郎", "太郎", "次郎").unwrap(), "次郎と次郎");
        assert_eq!(swap("太郎と", "太郎", "｜次郎《じろう》").unwrap(), "｜次郎《じろう》と");
        assert_eq!(swap("漢字《かんじ》", "かんじ", "もじ").unwrap(), "漢字《もじ》");
        assert_eq!(swap("一\n二\n三", "二", "").unwrap(), "一\n\n三");
        assert_eq!(swap("あ", "い", "う"), None);
    }

    #[test]
    fn emphasized_words_are_found_and_replaced() {
        let swap = |text: &str, query: &str, to: &str| replaced(text, query, to).map(|r| r.0);
        let text = "You **really mean** it";
        assert_eq!(swap(text, "really", "truly").unwrap(), "You **truly mean** it");
        assert_eq!(swap(text, "really mean", "said").unwrap(), "You said it");
        assert_eq!(swap(text, "You really", "They").unwrap(), "They** mean** it");
        assert_eq!(swap(text, "mean it", "do").unwrap(), "You **really **do");
        assert_eq!(swap(text, "You really mean it", "Go").unwrap(), "Go");
        // 英語の改行は、空白と同じ
        assert_eq!(swap("Get off\nthe roof!", "off the", "on the").unwrap(), "Get on the roof!");
        assert_eq!(swap("Get off\nthe roof!", "off\nthe", "on the").unwrap(), "Get on the roof!");
    }
}
