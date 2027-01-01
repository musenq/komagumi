//! 台本の文章を読み、セリフをフキダシに割り当てる。

mod english;

use crate::Page;
use crate::latin::is_wide;
use crate::manuscript::{Balloon, Row, Shape};
use crate::starter::is_blank;

/// 台本の1つのセリフ
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Line {
    pub page: PageMark,
    pub panel: Option<PanelMark>,
    /// 話す人
    pub speaker: Option<String>,
    pub text: String,
    /// 書き方から分かった形。分からなければ、ふつうのフキダシ
    pub shape: Option<Shape>,
}

/// 台本に書いてあるページ
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageMark {
    /// 見出しがない
    #[default]
    Any,
    Number(u32),
    /// コマの番号だけが書いてあるとき、番号が戻った所で次のページとみなす。0から数える
    Nth(usize),
}

/// 台本に書いてあるコマ
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelMark {
    /// 読む順で何番目か。1から数える
    Nth(usize),
    Id(String),
}

/// 読んだ台本
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Script {
    pub lines: Vec<Line>,
    /// 見出しでもセリフでもないとみなした行
    pub skipped: Vec<String>,
}

/// セリフの行き先
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub page: u32,
    pub panel: String,
    /// 書き換えるフキダシ。なければ新しく足す
    pub balloon: Option<String>,
}

/// 話す人の名前として読む長さ
const NAME: usize = 12;

/// 台本を読む。1行を1つのセリフとするか、`blocks` なら、空行までを1つのセリフとする
pub fn read(source: &str, blocks: bool) -> Script {
    if !source.contains(is_wide) {
        return english::read(source, blocks);
    }
    let rows: Vec<&str> = source.lines().map(str::trim).collect();
    // 「」でセリフを囲む台本では、囲んでいない行は、場面や動きの説明とみなす
    let quoted = rows.iter().any(|row| spoken(row).is_some());
    let mut script = Script::default();
    let mut turn = Turn::default();
    // 前の行に続けられるか
    let mut open = false;
    let mut at = 0;
    while at < rows.len() {
        let mut row = rows[at].to_owned();
        at += 1;
        if row.is_empty() {
            open = false;
            continue;
        }
        if let Some((found, rest)) = heading(&row) {
            open = false;
            turn.take(found);
            if rest.is_empty() {
                continue;
            }
            row = rest;
        }
        // 閉じるかっこまでは、行が変わっても1つのセリフ
        if let Some(close) = unclosed(&row)
            && let Some(end) = rows[at..].iter().take_while(|r| !r.is_empty()).position(|r| r.contains(close))
        {
            for next in &rows[at..=at + end] {
                row.push('\n');
                row.push_str(next);
            }
            at += end + 1;
        }
        let found = match spoken(&row).or_else(|| named(&row)).or_else(|| quoted.then(|| wondering(&row)).flatten()) {
            Some(found) => found,
            None if quoted && thought(&row).is_none() || is_note(&row) => {
                open = false;
                script.skipped.push(row);
                continue;
            }
            None => match thought(&row) {
                Some(text) => Line { text, shape: Some(Shape::Cloud), ..Line::default() },
                None if blocks && open => {
                    if let Some(last) = script.lines.last_mut() {
                        last.text.push('\n');
                        last.text.push_str(&row);
                    }
                    continue;
                }
                None => Line { text: row, ..Line::default() },
            },
        };
        open = true;
        script.lines.push(Line { page: turn.page, panel: turn.panel.clone(), ..found });
    }
    script
}

/// 開いたまま行が終わったかっこの、閉じる側
fn unclosed(row: &str) -> Option<char> {
    [('「', '」'), ('『', '』')].into_iter().find_map(|(open, close)| {
        let at = row.find(open)?;
        let (name, rest) = (&row[..at], &row[at..]);
        (name.chars().count() <= NAME * 2 && !rest.contains(close)).then_some(close)
    })
}

/// 場面や動きの説明とみなす書き出し
fn is_note(row: &str) -> bool {
    ["※", "//", "ト書き", "ト：", "ト:"].iter().any(|mark| row.starts_with(mark))
}

/// `名前「セリフ」` か `「セリフ」`
fn spoken(row: &str) -> Option<Line> {
    if is_note(row) {
        return None;
    }
    let (at, close) = [('「', '」'), ('『', '』')]
        .into_iter()
        .filter_map(|(open, close)| Some((row.find(open)?, close)))
        .min_by_key(|found| found.0)?;
    let text = row[at..].trim_end_matches('。').strip_suffix(close)?;
    let text = text.chars().next().map(|open| &text[open.len_utf8()..])?;
    let name = row[..at].trim_end_matches(['：', ':', ' ', '　']);
    // 「太郎（怒って）」のような、話し方の説明を除く
    let name = match name.find(['（', '(']) {
        Some(from) if name.ends_with(['）', ')']) => name[..from].trim(),
        _ => name,
    };
    is_name(name, true).then(|| line(name, text))
}

/// `名前：セリフ`
fn named(row: &str) -> Option<Line> {
    let at = row.find(['：', ':'])?;
    let (name, text) = (row[..at].trim(), &row[at..]);
    let text = text.chars().next().map(|mark| text[mark.len_utf8()..].trim())?;
    (!is_note(row) && !text.is_empty() && is_name(name, false)).then(|| match thought(text) {
        Some(text) => Line { shape: Some(Shape::Cloud), ..line(name, &text) },
        None => line(name, text),
    })
}

fn is_name(name: &str, or_empty: bool) -> bool {
    let odd =
        |c: char| "、。！？!?「」『』…".contains(c) || c.is_ascii_digit() && name.chars().all(|c| c.is_ascii_digit());
    (or_empty || !name.is_empty()) && name.chars().count() <= NAME && !name.contains(odd)
}

/// `名前（考えごと）`。「」でセリフを囲む台本だけで使う
fn wondering(row: &str) -> Option<Line> {
    let at = row.find(['（', '('])?;
    let (name, text) = (row[..at].trim(), thought(&row[at..])?);
    (!is_note(row) && is_name(name, false)).then(|| Line { shape: Some(Shape::Cloud), ..line(name, &text) })
}

/// `（考えごと）`
fn thought(row: &str) -> Option<String> {
    let inner = row.strip_prefix(['（', '('])?.strip_suffix(['）', ')'])?;
    (!inner.is_empty() && !inner.contains(['（', '('])).then(|| inner.trim().to_owned())
}

/// 話す人の名前から、形を決める
fn line(name: &str, text: &str) -> Line {
    let plain: String = name.chars().map(narrow).collect::<String>().to_uppercase();
    let is = |names: &[&str]| names.contains(&plain.as_str());
    let shape = if is(&["N", "NA", "ナレーション", "ナレ", "M", "モノローグ", "モノ", "語り"]) {
        Some(Shape::Box)
    } else if is(&["SE", "効果音", "擬音", "描き文字", "描き文"]) {
        Some(Shape::None)
    } else if is(&["心の声", "考え", "心"]) {
        Some(Shape::Cloud)
    } else {
        None
    };
    let speaker = (shape.is_none() && !name.is_empty()).then(|| name.to_owned());
    Line { speaker, text: text.trim().into(), shape, ..Line::default() }
}

/// 全角の英数字を半角にする
fn narrow(c: char) -> char {
    match c {
        '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        c => c,
    }
}

#[derive(Default)]
struct Heading {
    page: Option<u32>,
    panel: Option<PanelMark>,
}

/// 読んでいる所の、ページとコマ
#[derive(Default)]
struct Turn {
    page: PageMark,
    panel: Option<PanelMark>,
    /// 見出しのないページを数えた数
    count: usize,
}

impl Turn {
    /// 見出しの所へ進む
    fn take(&mut self, found: Heading) {
        if let Some(n) = found.page {
            (self.page, self.panel) = (PageMark::Number(n), None);
        }
        if let Some(mark) = found.panel {
            if let (PanelMark::Nth(new), Some(PanelMark::Nth(old)), PageMark::Any | PageMark::Nth(_)) =
                (&mark, &self.panel, self.page)
                && new <= old
            {
                self.count += 1;
            }
            if !matches!(self.page, PageMark::Number(_)) && matches!(mark, PanelMark::Nth(_)) {
                self.page = PageMark::Nth(self.count);
            }
            self.panel = Some(mark);
        }
    }
}

/// 英数字のIDだけの見出し `[p1]`
fn identified(row: &str) -> Option<Heading> {
    let id = row.strip_prefix('[')?.strip_suffix(']')?;
    let known = !id.is_empty()
        && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        && !id.chars().all(|c| c.is_ascii_digit());
    known.then(|| Heading { page: None, panel: Some(PanelMark::Id(id.into())) })
}

/// `■1ページ`、`2コマ目`、`P3`、`[p1]` などの見出しと、その後ろの文
fn heading(row: &str) -> Option<(Heading, String)> {
    const DECORATION: &str = "#＃■□◆◇●○◎▼▽★☆*＊=＝-―─【[［<〈《（(";
    const AFTER: &str = "】]］>〉》）)=＝-―─:：.．、・/／ 　\t*＊#＃";
    if let Some(found) = identified(row) {
        return Some((found, String::new()));
    }
    let plain: String = row.chars().map(narrow).collect();
    let mut rest = plain.trim_start_matches(|c: char| DECORATION.contains(c) || c.is_whitespace());
    let mut found = Heading::default();
    loop {
        if let (None, None, Some((n, after))) = (found.page, &found.panel, numbered(rest, &PAGE)) {
            (found.page, rest) = (Some(n), after);
        } else if let (None, Some((n, after))) = (&found.panel, numbered(rest, &PANEL)) {
            (found.panel, rest) = (Some(PanelMark::Nth(n as usize)), after);
        } else {
            break;
        }
        let trimmed = rest.trim_start_matches(|c| AFTER.contains(c));
        if trimmed.len() == rest.len() && !rest.is_empty() && !rest.starts_with(['「', '『', '（']) {
            // 「1ページ目をめくると…」のような、ふつうの文
            return None;
        }
        rest = trimmed;
    }
    (found.page.is_some() || found.panel.is_some()).then(|| {
        // 後ろの文は、全角の英数字も元のまま返す
        let skip = plain.chars().count() - rest.chars().count();
        (found, row.chars().skip(skip).collect())
    })
}

/// 番号の前と後ろに付く言葉
struct Names {
    before: &'static [&'static str],
    after: &'static [&'static str],
}

const PAGE: Names = Names {
    before: &["ページ", "PAGE", "Page", "page", "頁", "P.", "p.", "P", "p"],
    after: &["ページ目", "ページ", "頁目", "頁", "P", "p"],
};
const PANEL: Names = Names { before: &["コマ"], after: &["コマ目", "コマ", "こま目", "こま"] };

/// 番号と、その後ろ
fn numbered<'a>(text: &'a str, names: &Names) -> Option<(u32, &'a str)> {
    let digits = |text: &'a str| {
        let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
        let n: u32 = text[..end].parse().ok().filter(|n| *n > 0)?;
        Some((n, &text[end..]))
    };
    let text = text.strip_prefix('第').unwrap_or(text);
    if let Some((n, rest)) = digits(text) {
        let rest = rest.trim_start_matches(' ');
        return names.after.iter().find_map(|name| rest.strip_prefix(name)).map(|rest| (n, rest));
    }
    let rest = names.before.iter().find_map(|name| text.strip_prefix(name))?;
    digits(rest.trim_start_matches([' ', '　']))
}

/// 読む順のコマのID
pub fn panels(page: &Page) -> Vec<&str> {
    let placed: Vec<_> = page.layout.rows.iter().flat_map(Row::ids).collect();
    let free = page.panels.iter().map(|p| p.id.as_str()).filter(|id| !placed.contains(id));
    placed.iter().copied().chain(free).collect()
}

/// セリフの行き先を決める。`pages` は流し込むページ。まだ書いていないフキダシ（`replace` なら、書いてあるものも）を先に使い、
/// 足りない分は、コマに順に足す。行き先のないものは `None`
pub fn assign(lines: &[Line], pages: &[&Page], replace: bool) -> Vec<Option<Spot>> {
    let mut spots: Vec<Option<Spot>> = vec![None; lines.len()];
    let mut used: Vec<(u32, &str)> = vec![];
    let usable = |b: &&Balloon| {
        // 題名と描き文字は、セリフで書き換えない
        (is_blank(b.words()) || replace && b.shape != Shape::None)
            && pages.iter().any(|p| p.panels.iter().any(|p| p.id == b.panel))
    };
    let page_of = |line: &Line| match line.page {
        PageMark::Number(n) => pages.iter().find(|p| p.number == n).copied(),
        PageMark::Nth(i) => pages.get(i).copied(),
        PageMark::Any => pages.first().copied(),
    };

    // コマの分かっているもの
    for (line, spot) in lines.iter().zip(&mut spots) {
        let Some(mark) = &line.panel else { continue };
        let Some(page) = page_of(line) else { continue };
        let ids = panels(page);
        let panel = match mark {
            PanelMark::Nth(n) => ids.get(n - 1).copied(),
            PanelMark::Id(id) => ids.iter().copied().find(|p| p == id),
        };
        let Some(panel) = panel else { continue };
        let free = page
            .balloons
            .iter()
            .filter(|b| {
                line.shape != Some(Shape::None) && b.panel == panel && !used.contains(&(page.number, b.id.as_str()))
            })
            .find(usable);
        used.extend(free.map(|b| (page.number, b.id.as_str())));
        *spot = Some(Spot { page: page.number, panel: panel.into(), balloon: free.map(|b| b.id.clone()) });
    }

    // ページだけが分かっているものと、何も書いていないもの。続いている分を、まとめて割り当てる
    let mut at = 0;
    while at < lines.len() {
        let mark = lines[at].page;
        let many = lines[at..].iter().take_while(|l| l.panel.is_none() && l.page == mark).count();
        if many == 0 {
            at += 1;
            continue;
        }
        let among: Vec<&Page> = match mark {
            PageMark::Any => pages.to_vec(),
            _ => page_of(&lines[at]).into_iter().collect(),
        };
        spread(&lines[at..at + many], &mut spots[at..at + many], &among, &mut used, &usable);
        at += many;
    }
    spots
}

/// 台本にあって、作品にまだないページの、コマの数。`pages` は流し込むページ、`last` は作品の最後のページ。
/// 足すのは最後の続きだけなので、間に抜けた番号があれば、そこも空のページとして数える
pub fn missing(lines: &[Line], pages: &[u32], last: u32) -> Vec<usize> {
    /// 打ち間違いの大きな番号で、ページを作りすぎないための上限
    const MOST: u32 = 200;
    /// コマが書いていないページの、コマの数の目安
    const USUAL: [usize; 2] = [3, 6];
    let number = |line: &Line| match line.page {
        PageMark::Number(n) => Some(n),
        PageMark::Nth(i) => Some(match pages.get(i) {
            Some(n) => *n,
            None => last + (i + 1 - pages.len()) as u32,
        }),
        PageMark::Any => None,
    };
    let numbers: Vec<_> = lines.iter().map(number).collect();
    let end = numbers.iter().flatten().copied().filter(|n| *n <= last.saturating_add(MOST)).max().unwrap_or(last);
    let count = |page: u32| {
        let here = || lines.iter().zip(&numbers).filter(|(_, n)| **n == Some(page)).map(|(l, _)| l);
        let most = here().filter_map(|l| if let Some(PanelMark::Nth(n)) = &l.panel { Some(*n) } else { None }).max();
        most.unwrap_or_else(|| here().count().div_ceil(2).clamp(USUAL[0], USUAL[1]))
    };
    (last + 1..=end).map(count).collect()
}

/// セリフを、ページの中のフキダシとコマに、読む順に配る
fn spread<'a>(
    lines: &[Line],
    spots: &mut [Option<Spot>],
    pages: &[&'a Page],
    used: &mut Vec<(u32, &'a str)>,
    usable: &impl Fn(&&'a Balloon) -> bool,
) {
    let homes: Vec<(&Page, &str)> = pages.iter().flat_map(|p| panels(p).into_iter().map(|id| (*p, id))).collect();
    let place = |page: u32, panel: &str| homes.iter().position(|h| h.0.number == page && h.1 == panel);
    let mut open: Vec<_> = pages
        .iter()
        .flat_map(|p| p.balloons.iter().filter(usable).map(|b| (p.number, b)))
        .filter(|(n, b)| !used.contains(&(*n, b.id.as_str())))
        .filter_map(|(n, b)| Some((place(n, &b.panel)?, n, b)))
        .collect();
    open.sort_by_key(|o| o.0);
    let (mut open, mut last) = (open.into_iter(), 0);
    let mut rest = vec![];
    for (i, _) in lines.iter().enumerate().filter(|(_, l)| l.shape != Some(Shape::None)) {
        match open.next() {
            Some((home, page, b)) => {
                used.push((page, &b.id));
                spots[i] = Some(Spot { page, panel: b.panel.clone(), balloon: Some(b.id.clone()) });
                last = home;
            }
            None => rest.push(i),
        }
    }
    // 残りは、フキダシのないコマがあれば、そこへ。なければ、最後に使ったコマから後ろへ
    let empty = |h: &&(&Page, &str)| !h.0.balloons.iter().any(|b| b.panel == h.1);
    let after = &homes[last.min(homes.len())..];
    let mut targets: Vec<_> = after.iter().filter(empty).collect();
    if targets.is_empty() {
        targets = after.iter().collect();
    }
    let (n, m) = (rest.len(), targets.len());
    for (k, i) in rest.into_iter().enumerate() {
        let at = if n <= m { k } else { k * m / n };
        if let Some((page, panel)) = targets.get(at) {
            spots[i] = Some(Spot { page: page.number, panel: (*panel).into(), balloon: None });
        }
    }
    // 描き文字は、すぐ前のセリフ（なければ、すぐ後ろのセリフ）と同じコマに、新しく足す
    for i in (0..lines.len()).filter(|i| lines[*i].shape == Some(Shape::None)) {
        let near = spots[..i].iter().rev().chain(&spots[i..]).flatten().next().cloned();
        let first = homes.first().map(|(page, id)| Spot { page: page.number, panel: (*id).into(), balloon: None });
        spots[i] = near.map(|s| Spot { balloon: None, ..s }).or(first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::{parse_book, parse_page};

    fn texts(script: &Script) -> Vec<&str> {
        script.lines.iter().map(|l| l.text.as_str()).collect()
    }

    fn page(number: u32, balloons: &[(&str, &str)]) -> Page {
        let mut source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"p1\", \"p2\"] }, { height = 1, panels = [\"p3\"] }]\n".to_owned();
        for id in ["p3", "p1", "p2"] {
            source += &format!("[[panel]]\nid = \"{id}\"\n");
        }
        for (i, (panel, text)) in balloons.iter().enumerate() {
            source += &format!("[[balloon]]\nid = \"b{i}\"\npanel = \"{panel}\"\nat = [0.5, 0.5]\ntext = \"{text}\"\n");
        }
        Page { number, ..parse_page(&source, "t", &parse_book("schema = 1", "b").unwrap()).unwrap() }
    }

    fn places(spots: &[Option<Spot>]) -> Vec<String> {
        let show = |s: &Spot| format!("{}{}{}", s.page, s.panel, s.balloon.as_deref().unwrap_or("+"));
        spots.iter().map(|s| s.as_ref().map_or("-".into(), show)).collect()
    }

    #[test]
    fn a_script_with_names_is_read() {
        let script = read(
            "■１ページ\n1コマ目　教室。朝\n太郎「おはよう」\n花子（笑って）「おは\nよう！」\n\n2コマ目\nふたりが並んで歩く\nN：その日の朝\nSE「ガラッ」\n\
             太郎（ねむい……）\n（はやく帰りたい）\n【2ページ 1コマ】「え?」",
            false,
        );
        assert_eq!(
            texts(&script),
            ["おはよう", "おは\nよう！", "その日の朝", "ガラッ", "ねむい……", "はやく帰りたい", "え?"]
        );
        assert_eq!(script.skipped, ["教室。朝", "ふたりが並んで歩く"]);
        let of = |i: usize| (script.lines[i].page, script.lines[i].panel.clone());
        assert_eq!(of(0), (PageMark::Number(1), Some(PanelMark::Nth(1))));
        assert_eq!(of(4), (PageMark::Number(1), Some(PanelMark::Nth(2))));
        assert_eq!(of(6), (PageMark::Number(2), Some(PanelMark::Nth(1))));
        let shapes: Vec<_> = script.lines.iter().map(|l| l.shape).collect();
        let (cloud, text) = (Some(Shape::Cloud), Some(Shape::None));
        assert_eq!(shapes, [None, None, Some(Shape::Box), text, cloud, cloud, None]);
        assert_eq!(script.lines[1].speaker.as_deref(), Some("花子"));
        assert_eq!((&script.lines[2].speaker, script.lines[4].speaker.as_deref()), (&None, Some("太郎")));
        // 「」のない台本の（）は、ふつうの文字
        assert_eq!(texts(&read("はあ（ため息）\n太郎：（ねむい）", false)), ["はあ（ため息）", "ねむい"]);
    }

    #[test]
    fn plain_lines_are_speeches() {
        let source = "おはよう\nいい天気\n\n9時だ\n※ここで鐘が鳴る\n1ページ目をめくると、絵があった\nP2\n[p3]\nまたね";
        let script = read(source, false);
        assert_eq!(texts(&script), ["おはよう", "いい天気", "9時だ", "1ページ目をめくると、絵があった", "またね"]);
        assert_eq!(script.skipped, ["※ここで鐘が鳴る"]);
        assert_eq!(script.lines[4].page, PageMark::Number(2));
        assert_eq!(script.lines[4].panel, Some(PanelMark::Id("p3".into())));
        // 空行までを1つにするとき
        assert_eq!(texts(&read("おはよう\nいい天気\n\n9時だ", true)), ["おはよう\nいい天気", "9時だ"]);
        // 閉じないかっこは、次の行をのみ込まない
        assert_eq!(texts(&read("「あ\n\nい", false)), ["「あ", "い"]);
        assert_eq!(read("", false), Script::default());
        assert_eq!(texts(&read("10:30に集合", false)), ["10:30に集合"]);
    }

    #[test]
    fn panel_numbers_alone_tell_the_pages() {
        let script = read("1コマ目\nあ\n2コマ目\nい\n1コマ目\nう", false);
        let pages: Vec<_> = script.lines.iter().map(|l| l.page).collect();
        assert_eq!(pages, [PageMark::Nth(0), PageMark::Nth(0), PageMark::Nth(1)]);
        let (one, two) = (page(4, &[]), page(5, &[]));
        assert_eq!(places(&assign(&script.lines, &[&one, &two], false)), ["4p1+", "4p2+", "5p1+"]);
    }

    #[test]
    fn pages_that_are_not_made_yet_are_counted() {
        let script = read("2ページ\n5コマ目\nあ\n4ページ\nい\nう\n9999ページ\nえ", false);
        assert_eq!(missing(&script.lines, &[1, 2], 2), [3, 3]);
        assert_eq!(missing(&script.lines, &[], 1), [5, 3, 3]);
        let script = read("1コマ目\nあ\n2コマ目\nい\n1コマ目\nう\n4コマ目\nえ", false);
        assert_eq!(missing(&script.lines, &[3], 3), [4]);
        assert!(missing(&script.lines, &[2, 3], 3).is_empty() && missing(&[], &[], 0).is_empty());
    }

    #[test]
    fn blank_balloons_are_filled_before_new_ones() {
        let one = page(1, &[("p1", "セリフ"), ("p1", "もう書いた"), ("p3", "")]);
        let script = read("あ\nい\nう\nSE：ドン\nえ", false);
        assert_eq!(places(&assign(&script.lines, &[&one], false)), ["1p1b0", "1p3b2", "1p3+", "1p3+", "1p3+"]);
        assert_eq!(places(&assign(&script.lines, &[&one], true)), ["1p1b0", "1p1b1", "1p3b2", "1p3+", "1p3+"]);
        // 見出しのあるものは、そのコマへ。ないコマとページは、行き先なし
        let script = read("1コマ目\nあ\nい\n3コマ目\nう\n4コマ目\nえ\n9ページ\nお", false);
        assert_eq!(places(&assign(&script.lines, &[&one], false)), ["1p1b0", "1p1+", "1p3b2", "-", "-"]);
    }

    #[test]
    fn speeches_are_spread_over_empty_panels() {
        let (one, two) = (page(1, &[("p1", "もう書いた")]), page(2, &[]));
        let script = read(&"あ\n".repeat(5), false);
        let all = places(&assign(&script.lines, &[&one, &two], false));
        assert_eq!(all, ["1p2+", "1p3+", "2p1+", "2p2+", "2p3+"]);
        let script = read(&"あ\n".repeat(6), false);
        assert_eq!(places(&assign(&script.lines, &[&two], false)), ["2p1+", "2p1+", "2p2+", "2p2+", "2p3+", "2p3+"]);
        assert_eq!(places(&assign(&script.lines[..2], &[&two], false)), ["2p1+", "2p2+"]);
        assert_eq!(places(&assign(&script.lines[..1], &[], false)), ["-"]);
    }
}
