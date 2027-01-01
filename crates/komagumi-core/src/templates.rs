//! コマ割りのひな形。ページのコマを、読む順に当てはめる。

use serde_json::{Map, Value, json};

use crate::adjust::each_id;
use crate::edit::{Edit, apply};
use crate::layout::{Polygon, plan};
use crate::manuscript::{PageSetup, Panel, Row, SCHEMA};
use crate::{Page, Result};

/// 名前と段。コマは、読む順の番号で書く
const ALL: [(&str, &str); 28] = [
    ("1枚絵", r#"{ height = 1, panels = ["1"] }"#),
    ("上下に2つ", r#"{ height = 1, panels = ["1"] }, { height = 1, panels = ["2"] }"#),
    ("大きいコマと、下に1つ", r#"{ height = 2, panels = ["1"] }, { height = 1, panels = ["2"] }"#),
    ("縦長を2つ", r#"{ height = 1, panels = ["1", "2"] }"#),
    ("3段", r#"{ height = 1, panels = ["1"] }, { height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }"#),
    ("大きいコマと、下に2つ", r#"{ height = 3, panels = ["1"], slant = 8 }, { height = 2, panels = ["2", "3"] }"#),
    ("上に2つと、大きいコマ", r#"{ height = 2, panels = ["1", "2"], slant = 8 }, { height = 3, panels = ["3"] }"#),
    (
        "縦長のコマと、横に2段",
        r#"{ height = 1, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }] }"#,
    ),
    (
        "2段と、横に縦長のコマ",
        r#"{ height = 1, panels = [{ rows = [{ height = 1, panels = ["1"] }, { height = 1, panels = ["2"] }] }, "3"] }"#,
    ),
    ("2つずつ2段", r#"{ height = 1, panels = ["1", "2"] }, { height = 1, panels = ["3", "4"] }"#),
    (
        "間に2つをはさむ",
        r#"{ height = 2, panels = ["1"] }, { height = 2, panels = ["2", "3"], widths = [3, 2] }, { height = 2, panels = ["4"] }"#,
    ),
    (
        "斜めに分ける4つ",
        r#"{ height = 1, panels = ["1", "2"], widths = [3, 2], lean = [12], slant = 14 }, { height = 1, panels = ["3", "4"], widths = [2, 3], lean = [12] }"#,
    ),
    (
        "縦長のコマと、横に3段",
        r#"{ height = 1, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }, { height = 1, panels = ["4"] }] }] }"#,
    ),
    (
        "縦長と2段、下に大きいコマ",
        r#"{ height = 3, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }], widths = [2, 3] }, { height = 2, panels = ["4"] }"#,
    ),
    (
        "大きいコマ、下に2段と縦長",
        r#"{ height = 2, panels = ["1"] }, { height = 3, panels = [{ rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }, "4"], widths = [3, 2] }"#,
    ),
    (
        "4コマ",
        r#"{ height = 1, panels = ["1"] }, { height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }, { height = 1, panels = ["4"] }"#,
    ),
    (
        "2つ、1つ、2つ",
        r#"{ height = 2, panels = ["1", "2"], widths = [3, 2] }, { height = 2, panels = ["3"] }, { height = 2, panels = ["4", "5"], widths = [2, 3] }"#,
    ),
    (
        "大きいコマと、下に2つずつ",
        r#"{ height = 3, panels = ["1"], slant = 8 }, { height = 2, panels = ["2", "3"], widths = [2, 3] }, { height = 2, panels = ["4", "5"], widths = [3, 2] }"#,
    ),
    (
        "2つずつと、下に大きいコマ",
        r#"{ height = 2, panels = ["1", "2"], widths = [3, 2] }, { height = 2, panels = ["3", "4"], widths = [2, 3], slant = 8 }, { height = 3, panels = ["5"] }"#,
    ),
    (
        "縦長と2段、下に2つ",
        r#"{ height = 3, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }], widths = [2, 3] }, { height = 2, panels = ["4", "5"], widths = [3, 2] }"#,
    ),
    (
        "上に2つ、下に2段と縦長",
        r#"{ height = 2, panels = ["1", "2"], widths = [2, 3] }, { height = 3, panels = [{ rows = [{ height = 1, panels = ["3"] }, { height = 1, panels = ["4"] }] }, "5"], widths = [3, 2] }"#,
    ),
    (
        "2つずつ3段",
        r#"{ height = 1, panels = ["1", "2"], widths = [3, 2] }, { height = 1, panels = ["3", "4"], widths = [2, 3] }, { height = 1, panels = ["5", "6"], widths = [3, 2] }"#,
    ),
    (
        "1つ、2つ、3つ",
        r#"{ height = 3, panels = ["1"] }, { height = 2, panels = ["2", "3"], widths = [3, 2] }, { height = 2, panels = ["4", "5", "6"] }"#,
    ),
    (
        "2つ、3つ、1つ",
        r#"{ height = 2, panels = ["1", "2"], widths = [2, 3] }, { height = 2, panels = ["3", "4", "5"] }, { height = 3, panels = ["6"] }"#,
    ),
    (
        "縦長と2段、下に3つ",
        r#"{ height = 3, panels = ["1", { rows = [{ height = 1, panels = ["2"] }, { height = 1, panels = ["3"] }] }], widths = [2, 3] }, { height = 2, panels = ["4", "5", "6"] }"#,
    ),
    (
        "2つ、3つ、2つ",
        r#"{ height = 1, panels = ["1", "2"], widths = [3, 2] }, { height = 1, panels = ["3", "4", "5"] }, { height = 1, panels = ["6", "7"], widths = [2, 3] }"#,
    ),
    (
        "2つ、縦長と2段、2つ",
        r#"{ height = 2, panels = ["1", "2"], widths = [3, 2] }, { height = 3, panels = ["3", { rows = [{ height = 1, panels = ["4"] }, { height = 1, panels = ["5"] }] }], widths = [2, 3] }, { height = 2, panels = ["6", "7"], widths = [3, 2] }"#,
    ),
    (
        "2つずつ4段",
        r#"{ height = 1, panels = ["1", "2"], widths = [3, 2] }, { height = 1, panels = ["3", "4"], widths = [2, 3] }, { height = 1, panels = ["5", "6"], widths = [3, 2] }, { height = 1, panels = ["7", "8"], widths = [2, 3] }"#,
    ),
];

/// コマ割りのひな形
#[derive(Debug, Clone)]
pub struct Template {
    pub name: &'static str,
    /// コマの数
    pub count: usize,
    rows: Value,
}

/// 全部のひな形。コマの少ないものから並べる
pub fn all() -> Vec<Template> {
    ALL.iter()
        .filter_map(|(name, rows)| {
            let page: Value = toml::from_str(&format!("rows = [{rows}]")).ok()?;
            let rows = page["rows"].clone();
            let count = parse(&rows)?.iter().flat_map(Row::ids).count();
            Some(Template { name, count, rows })
        })
        .collect()
}

/// `count` 個のコマのある、新しいページの原稿
pub fn new_page(count: usize) -> Result<String> {
    /// コマの数ごとに、どの場面にも合わせやすいもの
    const PLAIN: [&str; 8] = [
        "1枚絵",
        "上下に2つ",
        "大きいコマと、下に2つ",
        "間に2つをはさむ",
        "2つ、1つ、2つ",
        "2つずつ3段",
        "2つ、3つ、2つ",
        "2つずつ4段",
    ];
    let count = count.max(1);
    let ids: Vec<_> = (1..=count).map(|n| format!("p{n}")).collect();
    let name = PLAIN.get(count - 1);
    let rows = match all().iter().find(|t| Some(&t.name) == name) {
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
    pub(crate) fn rows(&self, ids: &[String]) -> Value {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manuscript::{parse_book, parse_page};
    use crate::{Project, adjust::Sheet, arrange};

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
        assert_eq!(sheet.filled(), 1);
        assert_eq!(ids("1枚絵", source).unwrap(), "c");
        // 中身のないコマは、あとのものから消す
        assert_eq!(ids("縦長を2つ", source).unwrap(), "a,c");
        assert_eq!(ids("2つずつ2段", source).unwrap(), "a,b,c,p1");
        let full = source.replace("id = \"a\"", "id = \"a\"\nkeepout = [{ label = \"顔\", rect = [0, 0, 1, 1] }]");
        assert_eq!(ids("1枚絵", &full), None);
        // 全部が自由な形なら、段に戻す
        let free = apply(source, &sheet.free_panels().unwrap()).unwrap();
        assert_eq!(ids("3段", &free).unwrap(), "a,b,c");
    }
}
