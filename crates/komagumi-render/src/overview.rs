//! ページを見開きの形に並べて、1枚の絵にする。コマンド、MCP、編集画面のどれからも、これを使う。

use komagumi_core::compose::{Guides, scene};
use komagumi_core::edit::version;
use komagumi_core::manuscript::Side;
use komagumi_core::overview::overview as lay_out;
use komagumi_core::{Project, arrange};

use crate::export::ExportedPage;
use crate::{Area, Error, Options, Rendered, render};

pub struct Overview {
    pub image: Rendered,
    /// 並べたページ
    pub pages: Vec<ExportedPage>,
    /// 1ページの幅（px）
    pub page_width: u32,
}

/// `first_side` は1ページ目を置く側で、省くと作品の設定。解像度は、並べた大きさ（mm）から `dpi` で決める
pub fn overview(
    project: &Project,
    numbers: &[u32],
    first_side: Option<Side>,
    guides: Guides,
    dpi: impl Fn([f32; 2]) -> f32,
) -> Result<Overview, Error> {
    let mut project = project.clone();
    let setup = &mut project.book.page;
    // ページ番号の左右も、並べ方に合わせる
    let first_side = *setup.first_side.insert(first_side.unwrap_or(setup.first_side()));
    let plan = lay_out(numbers, setup.size, setup.direction, first_side)?;
    let options = Options { dpi: dpi(plan.scene.size), area: Area::Trim };
    let mut image = render(&plan.scene, options)?;
    let (mut pages, mut page_width) = (Vec::new(), 0);
    for (page, at) in plan.pages {
        let source = project.page_source(page)?;
        let scene = scene(arrange(&project, &project.parse_page(page, &source)?)?, guides)?;
        let drawn = render(&scene, options)?;
        page_width = drawn.width;
        image.paste(&drawn, at.map(|v| (v / 25.4 * options.dpi).round() as u32));
        pages.push(ExportedPage { page, version: version(&source), diagnostics: scene.diagnostics });
    }
    Ok(Overview { image, pages, page_width })
}
