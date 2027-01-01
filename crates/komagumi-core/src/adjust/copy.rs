//! フキダシのコピーと貼り付け。コピーしたものは、原稿と同じ書き方の文章で持つ。

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::parts::add;
use super::{Sheet, pair};
use crate::edit::Edit;
use crate::layout::{Point, Polygon};

/// コピーしたフキダシ
#[derive(Debug, Clone, PartialEq)]
pub struct Copied {
    balloons: Vec<Map<String, Value>>,
    /// もとのコマの大きさ（mm）。分からなければ空
    sizes: BTreeMap<String, Point>,
}

/// 貼り付ける所
#[derive(Debug, Clone, PartialEq)]
pub enum Onto {
    /// もとと同じ位置。コマを書けば、そのコマの中。同じ所にもうあれば、少しずらす
    Same(Option<String>),
    /// ページ上の位置（mm）を中心にする
    At(Point),
}

impl Copied {
    /// 原稿と同じ書き方の文章。ほかのアプリにも貼り付けられる
    pub fn text(&self) -> String {
        toml::to_string(&json!({ "balloon": self.balloons })).unwrap_or_default()
    }

    /// フキダシだけが書いてある文章を読む。ほかの文章なら `None`
    pub fn read(text: &str) -> Option<Self> {
        if !text.trim_start().starts_with("[[balloon]]") {
            return None;
        }
        let Value::Object(mut page) = toml::from_str(text).ok()? else { return None };
        let list: Vec<Map<String, Value>> = serde_json::from_value(page.remove("balloon")?).ok()?;
        let whole = |b: &Map<String, Value>| b["id"].is_string() && b["panel"].is_string() && point(&b["at"]).is_some();
        let keys = |b: &Map<String, Value>| ["id", "panel", "at", "text"].iter().all(|k| b.contains_key(*k));
        (page.is_empty() && !list.is_empty() && list.iter().all(|b| keys(b) && whole(b)))
            .then_some(Self { balloons: list, sizes: BTreeMap::new() })
    }
}

fn point(value: &Value) -> Option<Point> {
    let [x, y] = value.as_array()?.as_slice() else { return None };
    Some([x.as_f64()? as f32, y.as_f64()? as f32])
}

/// 原稿に書く順。場所を先に、長くなるセリフを最後に
fn turn(key: &str) -> usize {
    const FIRST: [&str; 4] = ["id", "panel", "at", "shape"];
    FIRST.iter().position(|k| *k == key).unwrap_or(FIRST.len() + usize::from(key == "text"))
}

fn size(frame: &Polygon) -> Point {
    let [l, t, r, b] = frame.bounds();
    [r - l, b - t]
}

impl Sheet {
    /// `source` は、このページの原稿
    pub fn copy(&self, source: &str, ids: &[String]) -> Option<Copied> {
        let page: Value = toml::from_str(source).ok()?;
        let chosen = |b: &&Value| b["id"].as_str().is_some_and(|id| ids.iter().any(|i| i == id));
        let list = page["balloon"].as_array()?.iter().filter(chosen).filter_map(|b| b.as_object().cloned());
        let balloons: Vec<_> = list.collect();
        let homes = balloons.iter().filter_map(|b| b.get("panel")?.as_str());
        let sizes = homes.filter_map(|p| Some((p.to_owned(), size(self.frame(p)?)))).collect();
        (!balloons.is_empty()).then_some(Copied { balloons, sizes })
    }

    /// 貼り付ける編集と、新しいID。`styles` は、この作品にある書体スタイル
    pub fn paste(&self, copied: &Copied, onto: &Onto, styles: &[String]) -> Option<(Vec<Edit>, Vec<String>)> {
        /// 同じ所に重なるときに、ずらす長さ（mm）
        const STEP: f32 = 5.0;
        let text = |b: &Map<String, Value>, key: &str| b.get(key).and_then(Value::as_str).map(str::to_owned);
        // 入れるコマと、ページ上の位置
        let mut places: Vec<(String, Point)> = vec![];
        for b in &copied.balloons {
            let home = text(b, "panel")?;
            let chosen = match onto {
                Onto::Same(Some(panel)) => Some(panel.clone()),
                Onto::At(p) => self.panel_at(*p).map(str::to_owned),
                Onto::Same(None) => None,
            };
            // 題名などは、コマの中に入れ直さない
            let chosen = chosen.filter(|_| self.panel(&home).is_some() || self.frame(&home).is_none());
            let usable = Some(home).filter(|home| self.frame(home).is_some());
            let home = chosen.or(usable).or_else(|| self.panels.first().map(|p| p.id.clone()))?;
            let center = self.frame(&home)?.at(point(b.get("at")?)?);
            places.push((home, center));
        }
        let by = match onto {
            Onto::At(p) => {
                let [l, t, r, b] = places.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, (_, c)| {
                    [a[0].min(c[0]), a[1].min(c[1]), a[2].max(c[0]), a[3].max(c[1])]
                });
                [p[0] - (l + r) / 2.0, p[1] - (t + b) / 2.0]
            }
            Onto::Same(_) => {
                // コマの外へ出ないよう、コマの中央のほうへずらす
                let gap = |axis: usize| -> f32 {
                    let gaps =
                        places.iter().filter_map(|(home, c)| Some(self.frame(home)?.at([0.5; 2])[axis] - c[axis]));
                    gaps.sum()
                };
                let across = if gap(0).abs() > 0.1 { gap(0) > 0.0 } else { !self.rtl };
                let step = [if across { STEP } else { -STEP }, if gap(1) < -0.1 { -STEP } else { STEP }];
                let taken = |by: Point| {
                    let same = |c: Point| move |o: Point| (c[0] - o[0]).hypot(c[1] - o[1]) < 1.0;
                    places.iter().any(|(_, c)| {
                        let same = same([c[0] + by[0], c[1] + by[1]]);
                        self.balloons.iter().any(|b| same(b.center))
                    })
                };
                (0..20).map(|i| step.map(|s| s * i as f32)).find(|by| !taken(*by)).unwrap_or_default()
            }
        };

        let mut names: Vec<(String, String)> = vec![];
        for b in &copied.balloons {
            let old = text(b, "id")?;
            let used = |id: &str| self.used(id) || names.iter().any(|n| n.1 == id);
            // ほかのページへ貼るときは、できるだけ同じ名前にする
            let new = if used(&old) { (1..).map(|n| format!("b{n}")).find(|id| !used(id))? } else { old.clone() };
            names.push((old, new));
        }
        let (mut edits, mut last) = (vec![], BTreeMap::<String, String>::new());
        for (i, (b, (home, center))) in copied.balloons.iter().zip(&places).enumerate() {
            let frame = self.frame(home)?;
            let (old_at, id) = (point(b.get("at")?)?, names[i].1.clone());
            let center = [center[0] + by[0], center[1] + by[1]];
            let mut values = b.clone();
            values.insert("id".into(), json!(id));
            values.insert("panel".into(), json!(home));
            values.insert("at".into(), pair(frame.ratio(center)));
            // 英語版だけの位置や相手は、もとのコマに合わせたもの
            if let Some(en) = values.get_mut("en").and_then(Value::as_object_mut) {
                ["at", "panel", "tail_to", "connect_to"].iter().for_each(|key| _ = en.remove(*key));
            }
            if let Some(to) = b.get("connect_to").and_then(Value::as_str) {
                // 相手も一緒にコピーしたときだけ、つないだままにする
                match names.iter().find(|n| n.0 == to) {
                    Some((_, new)) => _ = values.insert("connect_to".into(), json!(new)),
                    None => _ = values.remove("connect_to"),
                }
            }
            match b.get("tail_to") {
                Some(Value::String(label)) => {
                    let page = self.page.panels.iter().find(|p| p.id == *home);
                    if !page.is_some_and(|p| p.keepouts().any(|k| k.label == *label)) {
                        values.remove("tail_to");
                        values.remove("tail_gap");
                    }
                }
                Some(tip) => {
                    let tip = point(tip)?;
                    let whole = copied.sizes.get(b.get("panel")?.as_str()?).copied().unwrap_or_else(|| size(frame));
                    let tip = [0, 1].map(|k| center[k] + (tip[k] - old_at[k]) * whole[k]);
                    values.insert("tail_to".into(), pair(frame.ratio(tip)));
                }
                None => {}
            }
            // 枠で切れるのは、コマの中だけ
            if self.panel(home).is_none() {
                values.remove("clip");
            }
            if text(b, "style").is_some_and(|s| !styles.contains(&s)) {
                values.remove("style");
            }
            let mut values: Vec<_> = values.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            values.sort_by_key(|(k, _)| turn(k));
            let place = match last.get(home) {
                Some(before) => Some(("after", before)),
                // 同じコマに写すなら、もとのすぐ次に読む
                None => match self.balloons.iter().rfind(|b| b.panel == *home && names.iter().any(|n| n.0 == b.id)) {
                    Some(from) if matches!(onto, Onto::Same(_)) => Some(("after", &from.id)),
                    _ => self.marker(self.turn_in(home).1),
                },
            };
            edits.push(add("balloon", &values, place));
            last.insert(home.clone(), id);
        }
        Some((edits, names.into_iter().map(|n| n.1).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{placed_in, project_in};
    use super::*;
    use crate::edit::apply;

    const PAGE: &str = r#"schema = 1
[layout]
rows = [{ height = 1, panels = ["p1"] }, { height = 2, panels = ["p2"] }]
[[panel]]
id = "p1"
keepout = [{ label = "顔", rect = [0.1, 0.1, 0.2, 0.2] }]
[[panel]]
id = "p2"
[[balloon]]
id = "a"
panel = "p1"
at = [0.8, 0.3]
tail_to = [0.5, 0.6]
text = """
おはよう
ございます"""
[[balloon]]
id = "b"
panel = "p1"
at = [0.5, 0.5]
shape = "burst"
style = "shout"
tail_to = "顔"
connect_to = "a"
text = "ええっ"
"#;

    fn sheet(source: &str) -> Sheet {
        placed_in(&project_in(".".as_ref()), source).1
    }

    #[test]
    fn copies_keep_their_shape_and_links() {
        let source = PAGE.replace("style = \"shout\"\n", "");
        let s = sheet(&source);
        let copied = s.copy(&source, &["a".into(), "b".into()]).unwrap();
        let (edits, ids) = s.paste(&copied, &Onto::Same(None), &[]).unwrap();
        assert_eq!(ids, ["b1", "b2"]);
        let out = apply(&source, &edits).unwrap();
        let after = sheet(&out);
        let (a, new) = (s.balloon("a").unwrap(), after.balloon("b1").unwrap());
        assert!(out.contains("id = \"b1\"\npanel = \"p1\"\nat = ["), "{out}");
        // コマの中央のほうへ少しずれ、しっぽも同じだけずれる
        for (from, to) in [(a.center, new.center), (a.tip.unwrap(), new.tip.unwrap())] {
            assert!((from[0] - to[0] - 5.0).abs() < 0.2 && (to[1] - from[1] - 5.0).abs() < 0.2, "{from:?} {to:?}");
        }
        assert_eq!(after.balloon("b2").unwrap().connect_to.as_deref(), Some("b1"));
        assert!(
            out.matches("tail_to = \"顔\"").count() == 2 && out.matches("おはよう\nございます").count() == 2,
            "{out}"
        );

        // 文章にしても、同じものに戻る
        let read = Copied::read(&copied.text()).unwrap();
        assert_eq!(read.balloons, copied.balloons);
        for other in ["おはよう", "[[balloon]]\nid = 1", "[[balloon]]\n", "schema = 1\n", ""] {
            assert_eq!(Copied::read(other), None, "{other}");
        }
    }

    #[test]
    fn a_copy_fits_the_place_where_it_is_pasted() {
        let s = sheet(&PAGE.replace("style = \"shout\"\n", ""));
        let copied = s.copy(PAGE, &["b".into()]).unwrap();
        // 相手も顔も書体もない所では、つながず、しっぽも書体も付けない
        let (edits, _) = s.paste(&copied, &Onto::Same(Some("p2".into())), &["normal".into()]).unwrap();
        let Edit::Add { balloon: Some(b), after, .. } = &edits[0] else { panic!("{edits:?}") };
        assert_eq!((&b["panel"], &b["at"], &b["shape"]), (&json!("p2"), &json!([0.5, 0.5]), &json!("burst")));
        assert!(["connect_to", "tail_to", "style"].iter().all(|k| !b.contains_key(*k)), "{b:?}");
        assert_eq!(after.as_deref(), Some("b"));
        // 置きたい所を中心にする
        let at = s.frame("p2").unwrap().at([0.25, 0.75]);
        let (edits, _) = s.paste(&copied, &Onto::At(at), &["shout".into()]).unwrap();
        let Edit::Add { balloon: Some(b), .. } = &edits[0] else { panic!() };
        assert_eq!((&b["panel"], &b["at"], &b["style"]), (&json!("p2"), &json!([0.25, 0.75]), &json!("shout")));
        // しっぽの長さは、コマの大きさが違っても変わらない
        let copied = s.copy(PAGE, &["a".into()]).unwrap();
        let (edits, _) = s.paste(&copied, &Onto::Same(Some("p2".into())), &[]).unwrap();
        let Edit::Add { balloon: Some(b), .. } = &edits[0] else { panic!() };
        let down = point(&b["tail_to"]).unwrap()[1] - point(&b["at"]).unwrap()[1];
        let (small, large) = (size(s.frame("p1").unwrap()), size(s.frame("p2").unwrap()));
        assert!((down * large[1] - 0.3 * small[1]).abs() < 0.5, "{down}");
    }
}
