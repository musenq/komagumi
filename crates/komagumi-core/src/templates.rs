//! コマ割りのひな形。ページのコマを、読む順に当てはめる。

use serde_json::{Map, Value, json};

use crate::adjust::each_id;
use crate::edit::{Edit, apply, error};
use crate::layout::{Polygon, plan};
use crate::locale::english;
use crate::manuscript::{PageSetup, Panel, Row, SCHEMA, WHOLE_PAGE, parse_book, parse_page};
use crate::{Page, Project, Result, Scene, compose};

/// ひな形のもと。名前と説明は、日本語と英語
struct Source {
    name: [&'static str; 2],
    /// 向いている場面
    good_for: [&'static str; 2],
    /// 段。コマは、読む順の番号で書く
    rows: &'static str,
}

// 訳さない：英語の名前と並べて書いてある
const ALL: [Source; 28] = [
    Source {
        name: ["1枚絵", "Splash page"],
        good_for: [
            "見せ場、登場、情景、章の扉。1枚の絵をじっくり見せる",
            "Climaxes, entrances, wide views, chapter openers. Holds on a single image",
        ],
        rows: r#"{ height = 1, panels = ["1"] }"#,
    },
    Source {
        name: ["上下2分割", "2 rows"],
        good_for: [
            "対になる2つの場面や、動作の前と後。横長の絵向き",
            "Two contrasting moments, or before and after an action. Suits wide images",
        ],
        rows: r#"{ height = 1, panels = ["1"] }, { height = 1, panels = ["2"] }"#,
    },
    Source {
        name: ["上大＋下1コマ", "Large top + 1"],
        good_for: [
            "場所や出来事を大きく見せ、下に反応や引きを置く",
            "Shows a place or event large, then a reaction or a hook below",
        ],
        rows: r#"{ height = 2, panels = ["1"] }, { height = 1, panels = ["2"] }"#,
    },
    Source {
        name: ["左右2分割（縦長）", "2 tall panels"],
        good_for: [
            "全身や高さ、向かい合う2人の対比。縦長の絵向き",
            "Full figures, height, or two characters in contrast. Suits tall images",
        ],
        rows: r#"{ height = 1, panels = ["1", "2"] }"#,
    },
    Source {
        name: ["3段", "3 rows"],
        good_for: [
            "ゆっくり進む場面、静かな会話、時間の経過。横長の絵向き",
            "Slow scenes, quiet conversation, passing time. Suits wide images",
        ],
        rows: r#"{ height = 1, panels = ["1"] }, { height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }"#,
    },
    Source {
        name: ["上大＋下2コマ", "Large top + 2"],
        good_for: [
            "場所や登場を大きく見せてから、やり取りや反応へ移る。斜めの境界で少し勢いが付く",
            "Opens on a place or entrance, then moves to dialogue or reactions. The slanted border adds some energy",
        ],
        rows: r#"{ height = 3, panels = ["1"], slant = 8 }, { height = 2, panels = ["2", "3"] }"#,
    },
    Source {
        name: ["上2コマ＋下大", "2 + large bottom"],
        good_for: [
            "2コマでためて、下の大ゴマで見せる。驚き、決めの一言",
            "Builds over 2 panels, then pays off in the large one: a surprise or a key line",
        ],
        rows: r#"{ height = 2, panels = ["1", "2"], slant = 8 }, { height = 3, panels = ["3"] }"#,
    },
    Source {
        name: ["縦長＋2段", "Tall + 2 rows"],
        good_for: [
            "人物の全身や登場を先に見せ、続けて表情や手元を見せる",
            "A full figure or entrance first, then the face or hands",
        ],
        rows: r#"{ height = 1, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }] }"#,
    },
    Source {
        name: ["2段＋縦長", "2 rows + tall"],
        good_for: [
            "表情や手元を先に見せ、最後に全身や高さを見せる",
            "The face or hands first, then the full figure or height",
        ],
        rows: r#"{ height = 1, panels = [{ rows = [{ height = 1, panels = ["1"] }, { height = 1, panels = ["2"] }] }, "3"] }"#,
    },
    Source {
        name: ["2×2（4コマ）", "2 x 2 (4 panels)"],
        good_for: [
            "同じテンポの会話、4コママンガ。特に目立たせるコマがないとき",
            "Evenly paced dialogue or a 4-panel gag, when no panel needs to stand out",
        ],
        rows: r#"{ height = 1, panels = ["1", "2"] }, { height = 1, panels = ["3", "4"] }"#,
    },
    Source {
        name: ["1-2-1（中段2コマ）", "1-2-1 (2 in the middle)"],
        good_for: [
            "状況、やり取り、結果と順に進む場面。会話にも使いやすい",
            "Scenes that go from setup to exchange to result. Also works for dialogue",
        ],
        rows: r#"{ height = 2, panels = ["1"] }, { height = 2, panels = ["2", "3"], widths = [3, 2] }, { height = 2, panels = ["4"] }"#,
    },
    Source {
        name: ["斜め4コマ", "4 slanted panels"],
        good_for: [
            "走る、ぶつかる、言い争うなど、勢いのある場面",
            "Running, collisions, arguments, and other energetic scenes",
        ],
        rows: r#"{ height = 1, panels = ["1", "2"], widths = [3, 2], lean = [12], slant = 14 }, { height = 1, panels = ["3", "4"], widths = [2, 3], lean = [12] }"#,
    },
    Source {
        name: ["縦長＋3段", "Tall + 3 rows"],
        good_for: [
            "全身や高さ、落下を見せながら、横で短い動作や反応を3つ続ける",
            "A full figure, height, or a fall, alongside 3 short actions or reactions",
        ],
        rows: r#"{ height = 1, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }, { height = 1, panels = ["4"] }] }] }"#,
    },
    Source {
        name: ["上（縦長＋2段）＋下大", "(Tall + 2 rows) + large bottom"],
        good_for: [
            "人物と細部を見せてから、下の大ゴマで決める",
            "Shows a character and details, then lands on the large panel",
        ],
        rows: r#"{ height = 3, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }], widths = [2, 3] }, { height = 2, panels = ["4"] }"#,
    },
    Source {
        name: ["上大＋下（2段＋縦長）", "Large top + (2 rows + tall)"],
        good_for: [
            "大きな出来事のあと、反応を重ねて、縦長コマで締める",
            "A big event, then reactions, closing on the tall panel",
        ],
        rows: r#"{ height = 2, panels = ["1"] }, { height = 3, panels = [{ rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }, "4"], widths = [3, 2] }"#,
    },
    Source {
        name: ["縦4コマ", "4 rows"],
        good_for: [
            "同じ構図の繰り返しや、少しずつの変化。目元や手元など横長の絵向き",
            "Repeated framing or gradual change. Suits wide images such as eyes or hands",
        ],
        rows: r#"{ height = 1, panels = ["1"] }, { height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }, { height = 1, panels = ["4"] }"#,
    },
    Source {
        name: ["2-1-2", "2-1-2"],
        good_for: [
            "会話の途中で、横長のコマに反応や一言を大きく見せる",
            "Dialogue with one wide panel in the middle for a reaction or key line",
        ],
        rows: r#"{ height = 2, panels = ["1", "2"], widths = [3, 2] }, { height = 2, panels = ["3"] }, { height = 2, panels = ["4", "5"], widths = [2, 3] }"#,
    },
    Source {
        name: ["上大＋下2×2", "Large top + 2 x 2"],
        good_for: [
            "場所や出来事を大きく見せてから、会話を続ける",
            "Shows a place or event large, then continues with dialogue",
        ],
        rows: r#"{ height = 3, panels = ["1"], slant = 8 }, { height = 2, panels = ["2", "3"], widths = [2, 3] }, { height = 2, panels = ["4", "5"], widths = [3, 2] }"#,
    },
    Source {
        name: ["上2×2＋下大", "2 x 2 + large bottom"],
        good_for: [
            "会話や動きを細かく重ね、最後に見せ場や引きを置く",
            "Builds dialogue or action in small steps, then ends on a climax or hook",
        ],
        rows: r#"{ height = 2, panels = ["1", "2"], widths = [3, 2] }, { height = 2, panels = ["3", "4"], widths = [2, 3], slant = 8 }, { height = 3, panels = ["5"] }"#,
    },
    Source {
        name: ["上（縦長＋2段）＋下2コマ", "(Tall + 2 rows) + 2"],
        good_for: ["人物の登場や全身から、やり取りへ移る", "Moves from an entrance or full figure into an exchange"],
        rows: r#"{ height = 3, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }], widths = [2, 3] }, { height = 2, panels = ["4", "5"], widths = [3, 2] }"#,
    },
    Source {
        name: ["上2コマ＋下（2段＋縦長）", "2 + (2 rows + tall)"],
        good_for: [
            "やり取りのあと、細かい反応を挟んで、縦長コマで締める",
            "An exchange, then small reactions, closing on the tall panel",
        ],
        rows: r#"{ height = 2, panels = ["1", "2"], widths = [2, 3] }, { height = 3, panels = [{ rows = [{ height = 1, panels = ["3"] }, { height = 1, panels = ["4"] }] }, "5"], widths = [3, 2] }"#,
    },
    Source {
        name: ["2×3（6コマ）", "2 x 3 (6 panels)"],
        good_for: [
            "会話や説明が続く場面。コマの幅は段ごとに入れ替わる",
            "Longer dialogue or explanation. Panel widths alternate by row",
        ],
        rows: r#"{ height = 1, panels = ["1", "2"], widths = [3, 2] }, { height = 1, panels = ["3", "4"], widths = [2, 3] }, { height = 1, panels = ["5", "6"], widths = [3, 2] }"#,
    },
    Source {
        name: ["1-2-3", "1-2-3"],
        good_for: [
            "大きく始めて、だんだん細かく刻む。緊迫、慌ただしさ",
            "Starts large, then breaks into smaller beats. Tension or a rush",
        ],
        rows: r#"{ height = 3, panels = ["1"] }, { height = 2, panels = ["2", "3"], widths = [3, 2] }, { height = 2, panels = ["4", "5", "6"] }"#,
    },
    Source {
        name: ["2-3-1", "2-3-1"],
        good_for: [
            "細かいコマでためて、最後の大ゴマで見せる",
            "Builds in small panels, then pays off in the large last one",
        ],
        rows: r#"{ height = 2, panels = ["1", "2"], widths = [2, 3] }, { height = 2, panels = ["3", "4", "5"] }, { height = 3, panels = ["6"] }"#,
    },
    Source {
        name: ["上（縦長＋2段）＋下3コマ", "(Tall + 2 rows) + 3"],
        good_for: [
            "全身や登場のあと、短い動作や反応を3つ続ける",
            "A full figure or entrance, then 3 short actions or reactions",
        ],
        rows: r#"{ height = 3, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }], widths = [2, 3] }, { height = 2, panels = ["4", "5", "6"] }"#,
    },
    Source {
        name: ["2-3-2", "2-3-2"],
        good_for: [
            "人数の多い会話や、テンポの速いやり取り。中段で細かく刻む",
            "Group dialogue or quick exchanges, with faster beats in the middle row",
        ],
        rows: r#"{ height = 1, panels = ["1", "2"], widths = [3, 2] }, { height = 1, panels = ["3", "4", "5"] }, { height = 1, panels = ["6", "7"], widths = [2, 3] }"#,
    },
    Source {
        name: ["上2＋中（縦長＋2段）＋下2", "2 + (tall + 2 rows) + 2"],
        good_for: [
            "会話の途中に、縦長コマで人物の全身や登場を挟む",
            "Dialogue with a tall panel in the middle for a full figure or entrance",
        ],
        rows: r#"{ height = 2, panels = ["1", "2"], widths = [3, 2] }, { height = 3, panels = ["3", { rows = [{ height = 1, panels = ["4"] }, { height = 1, panels = ["5"] }] }], widths = [2, 3] }, { height = 2, panels = ["6", "7"], widths = [3, 2] }"#,
    },
    Source {
        name: ["2×4（8コマ）", "2 x 4 (8 panels)"],
        good_for: [
            "情報やセリフの多い場面、手順の説明。コマが小さいので、寄りの絵向き",
            "Dense information, dialogue, or step-by-step explanation. Panels are small, so close-ups work best",
        ],
        rows: r#"{ height = 1, panels = ["1", "2"], widths = [3, 2] }, { height = 1, panels = ["3", "4"], widths = [2, 3] }, { height = 1, panels = ["5", "6"], widths = [3, 2] }, { height = 1, panels = ["7", "8"], widths = [2, 3] }"#,
    },
];

/// コマ割りのひな形
#[derive(Debug, Clone)]
pub struct Template {
    /// 言葉によらない名前
    key: &'static str,
    pub name: &'static str,
    /// 向いている場面
    pub good_for: &'static str,
    /// コマの数
    pub count: usize,
    rows: Value,
}

/// 全部のひな形。コマの少ないものから並べる
pub fn all() -> Vec<Template> {
    ALL.iter()
        .filter_map(|Source { name, good_for, rows }| {
            let page: Value = toml::from_str(&format!("rows = [{rows}]")).ok()?;
            let rows = page["rows"].clone();
            let count = parse(&rows)?.iter().flat_map(Row::ids).count();
            let words = usize::from(english());
            Some(Template { key: name[0], name: name[words], good_for: good_for[words], count, rows })
        })
        .collect()
}

/// `count` 個のコマのある、新しいページの原稿
pub fn new_page(count: usize) -> Result<String> {
    /// コマの数ごとに、どの場面にも合わせやすいもの
    // 訳さない：ひな形を探すための名前
    const PLAIN: [&str; 8] =
        ["1枚絵", "上下2分割", "上大＋下2コマ", "1-2-1（中段2コマ）", "2-1-2", "2×3（6コマ）", "2-3-2", "2×4（8コマ）"];
    let count = count.max(1);
    let ids: Vec<_> = (1..=count).map(|n| format!("p{n}")).collect();
    let name = PLAIN.get(count - 1);
    let rows = match all().iter().find(|t| Some(&t.key) == name) {
        Some(template) => template.rows(&ids),
        None => ids.chunks(2).map(|two| json!({ "height": 1, "panels": two })).collect(),
    };
    let values = [("rows".to_owned(), rows)].into_iter().collect();
    let layout = Edit::Set { target: "layout".into(), values };
    let panels = ids.iter().map(|id| {
        let panel = Some([("id".to_owned(), json!(id))].into_iter().collect());
        Edit::Add { panel, balloon: None, before: None, after: None }
    });
    apply(&format!("schema = {SCHEMA}\n\n[layout]\n"), &std::iter::once(layout).chain(panels).collect::<Vec<_>>())
}

fn parse(rows: &Value) -> Option<Vec<Row>> {
    serde::Deserialize::deserialize(rows).ok()
}

impl Template {
    /// 読む順に `ids` を当てはめた段
    pub fn rows(&self, ids: &[String]) -> Value {
        let mut rows = self.rows.clone();
        each_id(&mut rows, &mut |id| {
            let at = id.as_str().and_then(|n| n.parse::<usize>().ok()).unwrap_or_default();
            *id = json!(ids.get(at.wrapping_sub(1)));
        });
        rows
    }

    /// 見本に描くコマの形。読む順
    pub fn shapes(&self, setup: &PageSetup) -> Vec<Polygon> {
        let ids: Vec<_> = (1..=self.count).map(|n| n.to_string()).collect();
        let page = |rows| {
            let panel = |id: &String| -> Option<Panel> { serde_json::from_value(json!({ "id": id })).ok() };
            let source: Map<String, Value> = [("schema".to_owned(), json!(SCHEMA))].into_iter().collect();
            let mut page: Page = serde_json::from_value(source.into()).ok()?;
            page.panels = ids.iter().filter_map(panel).collect();
            page.layout.rows = rows;
            Some(page)
        };
        let Some(page) = parse(&self.rows).and_then(page) else { return vec![] };
        let mut shapes = plan(&page, setup).shapes;
        ids.iter().filter_map(|id| shapes.remove(id)).map(|s| s.frame).collect()
    }
}

/// ひな形の形を並べた1枚の絵。`numbered` は、ひな形と、その上に書く番号。コマには読む順の数を入れる
pub fn samples(numbered: &[(usize, Template)], setup: &PageSetup) -> Result<Scene> {
    /// 横に並べる数と、見本1つの幅、見本の間隔、番号を書く所の高さ（mm）
    const ACROSS: usize = 7;
    const WIDTH: f32 = 30.0;
    const GAP: f32 = 4.0;
    const CAPTION: f32 = 7.0;
    let scale = WIDTH / setup.size[0];
    let [step_x, step_y] = [WIDTH + GAP, setup.size[1] * scale + CAPTION + GAP];
    let (across, down) = (numbered.len().clamp(1, ACROSS), numbered.len().div_ceil(ACROSS).max(1));
    let [w, h] = [across as f32 * step_x + GAP, down as f32 * step_y + GAP];
    let (mut panels, mut words) = (vec![], vec![]);
    let mut write = |text: String, panel: &str, at: [f32; 2], size: f32| {
        words.push(json!({
            "id": format!("t{}", words.len()), "panel": panel, "shape": "none", "horizontal": true,
            "at": at, "text": text, "font_scale": size,
        }));
    };
    for (i, (number, template)) in numbered.iter().enumerate() {
        let left = GAP + (i % ACROSS) as f32 * step_x;
        let top = GAP + CAPTION + (i / ACROSS) as f32 * step_y;
        let middle = [(left + WIDTH / 2.0) / w, (top - CAPTION / 2.0) / h];
        write(format!("No.{number}"), WHOLE_PAGE, middle, 1.2);
        for (n, shape) in template.shapes(setup).iter().enumerate() {
            let id = format!("p{number}-{}", n + 1);
            let points: Vec<_> = shape.0.iter().map(|[x, y]| [left + x * scale, top + y * scale]).collect();
            write((n + 1).to_string(), &id, [0.5, 0.5], 1.0);
            panels.push(json!({ "id": id, "polygon": points }));
        }
    }
    let size = format!("schema = 1\nlanguage = \"en\"\n[page]\nsize = [{w}, {h}]\nborder = 0.4\n");
    let project = Project { root: ".".into(), book: parse_book(&size, "")? };
    let page = json!({ "schema": SCHEMA, "panel": panels, "balloon": words });
    let page = toml::to_string(&page).map_err(|e| error(e.to_string()))?;
    compose(&project, &parse_page(&page, "", &project.book)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{adjust::Sheet, arrange, diagnostic::Rule};

    fn read(source: &str) -> (Sheet, Page, Project) {
        let project = Project { root: ".".into(), book: parse_book("schema = 1", "b").unwrap() };
        let page = parse_page(source, "p", &project.book).unwrap();
        let a = arrange(&project, &page).unwrap();
        assert!(a.diagnostics.is_empty(), "{:?}\n{source}", a.diagnostics);
        (Sheet::new(&a, &page, &project.book.page, source), page, project)
    }

    #[test]
    fn every_template_makes_a_sound_page() {
        let all = all();
        assert_eq!(all.len(), ALL.len());
        assert!(all.is_sorted_by_key(|t| t.count));
        let one = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"a\"] }]\n[[panel]]\nid = \"a\"\nbleed = [\"top\", \"bottom\"]\n";
        for t in &all {
            let source = apply(one, &read(one).0.use_template(t).unwrap()).unwrap();
            let (_, page, project) = read(&source);
            let ids: Vec<_> = page.layout.rows.iter().flat_map(Row::ids).collect();
            assert_eq!((ids.len(), ids[0]), (t.count, "a"), "{}", t.name);
            // 番号の順に読む
            assert_eq!(t.rows(&(1..=t.count).map(|n| n.to_string()).collect::<Vec<_>>()), t.rows, "{}", t.name);
            let order: Vec<_> = parse(&t.rows).unwrap().iter().flat_map(Row::ids).map(str::to_owned).collect();
            assert!(order.iter().enumerate().all(|(i, id)| *id == (i + 1).to_string()), "{}", t.name);
            let shapes = t.shapes(&project.book.page);
            assert_eq!(shapes.len(), t.count);
            // 見本と、使った結果が同じ形になる
            let now = plan(&page, &project.book.page).shapes;
            assert!(ids.iter().zip(&shapes).all(|(id, shape)| now[*id].frame == *shape), "{}", t.name);
        }
    }

    #[test]
    fn samples_show_every_panel_with_its_order() {
        let all: Vec<_> = (1..).zip(all()).collect();
        let setup = parse_book("schema = 1", "b").unwrap().page;
        let scene = samples(&all, &setup).unwrap();
        // 番号と絵の数が合い、文字がコマや紙からはみ出していない
        let wrong: Vec<_> = scene.diagnostics.iter().filter(|d| d.rule != Rule::ManyPanels).collect();
        assert!(wrong.is_empty(), "{wrong:?}");
        let few = samples(&all[..3], &setup).unwrap();
        assert!(few.size[0] < scene.size[0] && few.size[1] < scene.size[1]);
    }

    #[test]
    fn a_page_is_made_with_the_wanted_panels() {
        for count in 1..=11 {
            let source = new_page(count).unwrap();
            let page = parse_page(&source, "p", &parse_book("schema = 1", "b").unwrap()).unwrap();
            assert_eq!(page.layout.rows.iter().flat_map(Row::ids).count(), count);
        }
        assert!(new_page(3).unwrap().starts_with("schema = 1\n\n[layout]\nrows = [\n  {"), "{}", new_page(3).unwrap());
    }

    #[test]
    fn only_empty_panels_are_taken_away() {
        let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"a\", \"b\"] }, { height = 1, panels = [\"c\"] }]\n\
            [[panel]]\nid = \"a\"\n[[panel]]\nid = \"b\"\n[[panel]]\nid = \"c\"\n\
            [[balloon]]\nid = \"b1\"\npanel = \"c\"\nat = [0.5, 0.5]\ntext = \"あ\"\n";
        let (sheet, all) = (read(source).0, all());
        let ids = |name: &str, source: &str| {
            let t = all.iter().find(|t| t.name == name).unwrap();
            let edits = read(source).0.use_template(t)?;
            let page = read(&apply(source, &edits).unwrap()).1;
            Some(page.layout.rows.iter().flat_map(Row::ids).collect::<Vec<_>>().join(","))
        };
        assert_eq!((sheet.filled(), sheet.kept()), (1, 1));
        assert_eq!(ids("1枚絵", source).unwrap(), "c");
        // 中身のないコマは、あとのものから消す
        assert_eq!(ids("左右2分割（縦長）", source).unwrap(), "a,c");
        assert_eq!(ids("2×2（4コマ）", source).unwrap(), "a,b,c,p1");
        let full = source.replace("id = \"a\"", "id = \"a\"\nkeepout = [{ label = \"顔\", rect = [0, 0, 1, 1] }]");
        assert_eq!(ids("1枚絵", &full), None);
        // 全部が自由な形なら、段に戻す
        let free = apply(source, &sheet.free_panels().unwrap()).unwrap();
        assert_eq!(ids("3段", &free).unwrap(), "a,b,c");
    }

    #[test]
    fn panels_awaiting_art_are_kept() {
        let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"a\", \"b\", \"c\"] }]\n\
            [[panel]]\nid = \"a\"\nart = \"顔\"\n[[panel]]\nid = \"b\"\n[[panel]]\nid = \"c\"\nart = \"手\"\n";
        let (sheet, all) = (read(source).0, all());
        assert_eq!((sheet.filled(), sheet.kept()), (2, 2));
        assert!(sheet.use_template(&all[0]).is_none());
        let two = all.iter().find(|t| t.count == 2).unwrap();
        let after = read(&apply(source, &sheet.use_template(two).unwrap()).unwrap()).1;
        assert_eq!(after.panels.iter().map(|p| p.art.as_deref()).collect::<Vec<_>>(), [Some("顔"), Some("手")]);
    }

    #[test]
    fn balloons_only_in_the_english_edition_are_kept() {
        let source = "schema = 1\n[layout]\nrows = [{ height = 1, panels = [\"a\", \"b\", \"c\"] }]\n\
            [[panel]]\nid = \"a\"\n[[panel]]\nid = \"b\"\n[[panel]]\nid = \"c\"\n\
            [[balloon]]\nid = \"b1\"\npanel = \"a\"\nat = [0.5, 0.5]\ntext = \"あ\"\n";
        let only =
            format!("{source}[[balloon]]\nid = \"b2\"\npanel = \"c\"\nat = [0.5, 0.5]\nonly = \"en\"\ntext = \"Hi\"\n");
        let moved = format!("{source}en = {{ text = \"Hi\", panel = \"c\" }}\n");
        let all = all();
        for source in [only, moved] {
            let sheet = read(&source).0;
            assert_eq!((sheet.filled(), sheet.kept()), (2, 2), "{source}");
            assert!(sheet.use_template(&all[0]).is_none(), "{source}");
            // 空のコマから消し、英語版だけで使うコマは残す
            let two = all.iter().find(|t| t.count == 2).unwrap();
            let after = apply(&source, &sheet.use_template(two).unwrap()).unwrap();
            let ids: Vec<_> = read(&after).1.layout.rows.iter().flat_map(Row::ids).map(str::to_owned).collect();
            assert_eq!(ids, ["a", "c"], "{after}");
            assert!(after.contains("Hi"), "{after}");
        }
    }
}
