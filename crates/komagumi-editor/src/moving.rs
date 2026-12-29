//! マウスで動かした結果の保存。動かしている間にAIやほかのアプリが変えたところは、上書きしない。

use std::path::Path;

use komagumi_core::adjust::{Drag, Grip, Sheet};
use komagumi_core::edit::{ApplyError, Edit, Request, apply_request, version};
use komagumi_core::layout::Point;
use komagumi_core::{Page, Project};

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
    pub fn trial(&self) -> Option<&Edit> {
        self.drag.as_ref().filter(|_| !self.saved).map(|d| &d.edit)
    }
}

pub const CHANGED: &str =
    "動かしている間に、AIかほかのアプリが同じところを書き換えたので、動かすのをやめました。もう一度動かしてください";

/// 編集を保存して、新しい原稿を返す。`base` のときと同じところが変わっていたら断る。ほかの場所の変更は残る
pub fn save(root: &Path, number: u32, base: &Page, edit: &Edit) -> Result<Page, String> {
    const TRIES: usize = 5;
    let project = Project::open(root).map_err(|e| e.to_string())?;
    for _ in 0..TRIES {
        let source = project.page_source(number).map_err(|e| e.to_string())?;
        let now = project.parse_page(number, &source).map_err(|e| e.to_string())?;
        let place = place(&now, edit);
        if place.is_none() || place != self::place(base, edit) {
            return Err(CHANGED.into());
        }
        match apply_request(&project, number, &Request { version: version(&source), edits: vec![edit.clone()] }, false)
        {
            Ok(saved) => return project.parse_page(number, &saved).map_err(|e| e.to_string()),
            // 読んでから書くまでの間に変わった。もう一度読んで比べる
            Err(ApplyError::Stale { .. }) => {}
            Err(ApplyError::Failed(e)) => return Err(e.to_string()),
        }
    }
    Err(CHANGED.into())
}

/// 動かすものの位置を決めている項目。セリフのように、位置に関わらないものは含めない
fn place(page: &Page, edit: &Edit) -> Option<String> {
    let Edit::Set { target, .. } = edit else { return None };
    let layout = &page.layout;
    if target == "layout" {
        return Some(format!("{layout:?}"));
    }
    let panel = |id: &str| page.panels.iter().find(|p| p.id == id);
    match page.balloons.iter().find(|b| b.id == *target) {
        Some(b) => Some(format!("{:?}", (layout, &b.panel, &panel(&b.panel)?.polygon, b.at, &b.tail_to, b.shape))),
        None => Some(format!("{:?}", (layout, panel(target)?))),
    }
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
        let saved = save(&work.0, 1, &base, &balloon).unwrap();
        assert_eq!(saved.balloons[0].at, [0.2, 0.3]);
        assert!(file().contains("やあ") && file().contains("font_scale = 0.9"));
        // 続けて動かせる
        let again = edit(json!({"op": "set", "target": "b1", "at": [0.4, 0.4]}));
        assert!(save(&work.0, 1, &saved, &again).is_ok());
        // 同じフキダシの位置、コマの形、フキダシそのものが変わっていたら断る
        for changed in [
            PAGE.replacen("at = [0.5, 0.5]", "at = [0.6, 0.5]", 1),
            PAGE.replace("panels = [\"p1\", \"p2\"]", "panels = [\"p1\", \"p2\"], widths = [2, 1]"),
            PAGE.replace("id = \"b1\"", "id = \"b7\""),
        ] {
            work.write("pages/001.toml", &changed);
            assert_eq!(save(&work.0, 1, &base, &balloon).err().as_deref(), Some(CHANGED));
            assert_eq!(file(), changed);
        }
        let rows = edit(json!({"op": "set", "target": "layout", "rows": [
            {"height": 1, "panels": ["p1", "p2"], "widths": [3, 2]}]}));
        assert!(save(&work.0, 1, &base, &rows).is_ok());
        assert!(save(&work.0, 1, &base, &rows).is_err());
    }
}
