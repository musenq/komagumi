//! マウスで動かした結果の保存。動かしている間にAIやほかのアプリが変えたところは、上書きしない。

use std::path::Path;

use komagumi_core::adjust::{Drag, Grip, Sheet};
use komagumi_core::edit::{ApplyError, Edit, Request, apply_request, version};
use komagumi_core::layout::Point;
use komagumi_core::manuscript::{HEADER, Language, WHOLE_PAGE};
use komagumi_core::{Page, Project, tr};

/// 動かしているもの。離して保存したあとも、読み直すまでは残す
pub struct Moving {
    pub page: u32,
    /// つかんだときの配置と原稿
    pub sheet: Sheet,
    pub base: Page,
    /// つかんだものと、つかんだ位置。拡大率のつまみを動かしているときは空
    pub held: Option<(Grip, Point)>,
    /// どれだけ動かしたか。まだ動かしていなければ空
    pub drag: Option<Drag>,
    pub saved: bool,
}

impl Moving {
    /// 絵で確かめるための、まだ保存していない編集
    pub fn trial(&self) -> Option<&[Edit]> {
        self.drag.as_ref().filter(|_| !self.saved).map(|d| d.edits.as_slice())
    }
}

pub fn changed() -> &'static str {
    tr!(
        "操作中にAIまたは他のアプリが同じ箇所を変更したため、反映を中止しました。もう一度やり直してください",
        "An AI or another app modified the same item while you were editing, so your change was not applied. Try again"
    )
}

/// 編集を保存して、新しい原稿を返す。`base` のときと同じところが変わっていたら断る。ほかの場所の変更は残る
pub fn save(
    (root, edition): (&Path, Option<Language>),
    number: u32,
    base: &Page,
    edits: &[Edit],
) -> Result<Page, String> {
    const TRIES: usize = 5;
    let project = Project::open_as(root, edition).map_err(|e| e.to_string())?;
    let places = |page: &Page| edits.iter().map(|e| place(page, e)).collect::<Option<Vec<_>>>();
    for _ in 0..TRIES {
        let source = project.page_source(number).map_err(|e| e.to_string())?;
        let now = project.parse_page(number, &source).map_err(|e| e.to_string())?;
        let found = places(&now);
        if found.is_none() || found != places(base) {
            return Err(changed().into());
        }
        match apply_request(&project, number, &Request { version: version(&source), edits: edits.to_vec() }, false) {
            Ok(saved) => return project.parse_page(number, &saved).map_err(|e| e.to_string()),
            // 読んでから書くまでの間に変わった。もう一度読んで比べる
            Err(ApplyError::Stale { .. }) => {}
            Err(ApplyError::Failed(e)) => return Err(e.to_string()),
        }
    }
    Err(changed().into())
}

/// コマとフキダシの、書いてある順のID
fn ids(page: &Page) -> String {
    let (panels, balloons) = (page.panels.iter().map(|p| &p.id), page.balloons.iter().map(|b| &b.id));
    format!("{:?}", (panels.collect::<Vec<_>>(), balloons.collect::<Vec<_>>()))
}

/// 編集の結果を決めている項目。セリフのように、関わらないものは含めない。対象がないか、足すIDがもうあれば `None`
fn place(page: &Page, edit: &Edit) -> Option<String> {
    let layout = &page.layout;
    let panel = |id: &str| page.panels.iter().find(|p| p.id == id);
    // 見ている版に出していないものも、出すように変えられる
    let balloon = |id: &str| page.balloons.iter().chain(&page.unseen).find(|b| b.id == id);
    Some(match edit {
        Edit::Set { target, .. } if target == "layout" => format!("{layout:?}"),
        Edit::Set { target, values } => {
            let field = |key: &String| {
                if key == "id" {
                    // 新しい名前が、先に使われていないか
                    panel(target).map(drop).or(balloon(target).map(drop))?;
                    return Some(ids(page));
                }
                Some(match (balloon(target), key.as_str()) {
                    (Some(b), "text") => b.words().to_owned(),
                    (Some(b), "only" | "en") => format!("{:?}", (b.only, &b.en)),
                    (Some(b), "style") => format!("{:?}", (&b.style, b.style_by_shape)),
                    (Some(b), "font_scale") => b.font_scale.to_string(),
                    (Some(b), "size" | "wrap") => format!("{:?}", (b.size, b.wrap)),
                    (Some(b), "tail_gap") => format!("{:?}", (&b.tail_to, b.tail_gap)),
                    (Some(b), "clip") => b.clip.to_string(),
                    (Some(b), "horizontal") => b.horizontal.to_string(),
                    (Some(b), "connect_to") => format!("{:?}", b.connect_to),
                    (Some(b), _) => {
                        // ページに直接置いた文字には、基準のコマがない
                        let polygon = panel(&b.panel).map(|p| &p.polygon);
                        format!("{:?}", (layout, &b.panel, polygon, b.at, &b.tail_to, b.shape, b.angle))
                    }
                    (None, "image") => format!("{:?}", panel(target)?.image),
                    (None, "art") => format!("{:?}", panel(target)?.art),
                    (None, "keepout") => {
                        let p = panel(target)?;
                        format!("{:?}", (&p.image, &p.keepout))
                    }
                    (None, "cutout") => {
                        let p = panel(target)?;
                        // コマの絵に重ねているときは、コマの絵の置き方でも位置が変わる
                        let follows = p.cutout.as_ref().is_some_and(|c| c.at.is_none() && c.height.is_none());
                        let behind = follows.then_some((&p.image, p.focus, p.zoom, p.flip));
                        format!("{:?}", (layout, &p.polygon, &p.cutout, behind))
                    }
                    (None, "continues") => format!("{:?}", (&panel(target)?.image, &panel(target)?.continues)),
                    (None, "flip") => panel(target)?.flip.to_string(),
                    (None, "border") => panel(target)?.border.to_string(),
                    (None, "bleed") => format!("{:?}", panel(target)?.bleed),
                    (None, _) => format!("{:?}", (layout, panel(target)?)),
                })
            };
            format!("{:?}", values.keys().map(field).collect::<Option<Vec<_>>>()?)
        }
        // 消すものに、知らない変更が入っていないか確かめる
        Edit::Remove { target } => match balloon(target) {
            Some(b) => format!("{b:?}"),
            None => {
                let inside: Vec<_> = page.balloons.iter().filter(|b| b.panel == *target).collect();
                format!("{:?}", (panel(target)?, inside))
            }
        },
        Edit::Move { .. } => ids(page),
        Edit::Add { panel: new, balloon: text, .. } => {
            let id = new.iter().chain(text).find_map(|m| m.get("id")?.as_str())?;
            if panel(id).is_some() || balloon(id).is_some() {
                return None;
            }
            if let Some(inside) = text.as_ref().and_then(|b| b.get("panel")?.as_str()) {
                panel(inside).map(drop).or([WHOLE_PAGE, HEADER].contains(&inside).then_some(()))?;
            }
            String::new()
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::{PAGE, Work};

    fn edit(value: serde_json::Value) -> Edit {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn only_the_same_place_is_refused() {
        let work = Work::new("moving");
        let base = Project::open(&work.0).unwrap().page(1).unwrap();
        let file = || std::fs::read_to_string(work.0.join("pages/001.toml")).unwrap();
        let balloon = edit(json!({"op": "set", "target": "b1", "at": [0.2, 0.3]}));
        // 同じフキダシのセリフと、別のフキダシの位置が変わっても、動かせる
        let by_ai = PAGE.replace("おはよう", "やあ").replace("id = \"b2\"", "id = \"b2\"\nfont_scale = 0.9");
        work.write("pages/001.toml", &by_ai);
        let saved = save((&work.0, None), 1, &base, std::slice::from_ref(&balloon)).unwrap();
        assert_eq!(saved.balloons[0].at, [0.2, 0.3]);
        assert!(file().contains("やあ") && file().contains("font_scale = 0.9"));
        // 続けて動かせる
        let again = edit(json!({"op": "set", "target": "b1", "at": [0.4, 0.4]}));
        assert!(save((&work.0, None), 1, &saved, &[again]).is_ok());
        // 同じフキダシの位置、コマの形、フキダシそのものが変わっていたら断る
        for edited in [
            PAGE.replacen("at = [0.5, 0.5]", "at = [0.6, 0.5]", 1),
            PAGE.replace("panels = [\"p1\", \"p2\"]", "panels = [\"p1\", \"p2\"], widths = [2, 1]"),
            PAGE.replace("id = \"b1\"", "id = \"b7\""),
        ] {
            work.write("pages/001.toml", &edited);
            assert_eq!(
                save((&work.0, None), 1, &base, std::slice::from_ref(&balloon)).err().as_deref(),
                Some(changed())
            );
            assert_eq!(file(), edited);
        }
        let rows = edit(json!({"op": "set", "target": "layout", "rows": [
            {"height": 1, "panels": ["p1", "p2"], "widths": [3, 2]}]}));
        assert!(save((&work.0, None), 1, &base, std::slice::from_ref(&rows)).is_ok());
        assert!(save((&work.0, None), 1, &base, std::slice::from_ref(&rows)).is_err());
    }

    #[test]
    fn parts_changed_by_others_are_not_removed() {
        let work = Work::new("removing");
        let base = Project::open(&work.0).unwrap().page(1).unwrap();
        let gone = [
            edit(json!({"op": "remove", "target": "b1"})),
            edit(json!({"op": "set", "target": "layout", "rows": [{"height": 1, "panels": ["p2"]}]})),
            edit(json!({"op": "remove", "target": "p1"})),
        ];
        // 消すコマの中のセリフが直されていたら、断る
        work.write("pages/001.toml", &PAGE.replace("おはよう", "やあ"));
        assert_eq!(save((&work.0, None), 1, &base, &gone).err().as_deref(), Some(changed()));
        // 別のコマのセリフなら、消してもその変更は残る
        work.write("pages/001.toml", &PAGE.replace("こんにちは", "やあ"));
        let saved = save((&work.0, None), 1, &base, &gone).unwrap();
        assert_eq!((saved.panels.len(), saved.balloons[0].text.as_str()), (1, "やあ"));
        // 同じ名前のものを、先に足されていたら断る
        let added = edit(json!({"op": "add", "balloon": {"id": "b2", "panel": "p2", "at": [0.2, 0.2], "text": "ね"}}));
        assert_eq!(save((&work.0, None), 1, &base, &[added]).err().as_deref(), Some(changed()));
    }
}
