//! 見本のページ。セリフの書き換え、組版、描画はすべて本体の処理を使う

use komagumi_core::edit::{self, Edit};
use komagumi_core::manuscript::parse_book;
use komagumi_core::{Project, arrange, compose};
use komagumi_render::{Area, Options, Rendered};

const SOURCE: &str = include_str!("page.toml");

pub struct Page {
    project: Project,
}

pub struct Picture {
    pub image: Rendered,
    /// フキダシのIDと範囲。ページの左上を0、右下を1とする [左, 上, 右, 下]
    pub balloons: Vec<(String, [f32; 4])>,
}

impl Page {
    pub fn new() -> Self {
        let book = parse_book("schema = 1\ntitle = \"日本語入力の試作\"\n", "komagumi.toml").expect("見本は読める");
        Self { project: Project { root: ".".into(), book } }
    }

    /// セリフを入れて描く
    pub fn draw(&self, texts: &[(String, String)], dpi: f32) -> Result<Picture, String> {
        let edits: Vec<Edit> = texts
            .iter()
            .map(|(id, text)| Edit::Set {
                target: id.clone(),
                values: [("text".to_owned(), text.clone().into())].into_iter().collect(),
            })
            .collect();
        let source = edit::apply(SOURCE, &edits).map_err(|e| e.to_string())?;
        let page = self.project.parse_page(1, &source).map_err(|e| e.to_string())?;
        let placed = arrange(&self.project, &page).map_err(|e| e.to_string())?;
        let [w, h] = placed.size;
        let balloons = placed
            .balloons
            .iter()
            .map(|b| {
                let ([x, y], [rx, ry]) = (b.center, b.radius);
                (b.id.clone(), [(x - rx) / w, (y - ry) / h, (x + rx) / w, (y + ry) / h])
            })
            .collect();
        let scene = compose(&self.project, &page).map_err(|e| e.to_string())?;
        let image = komagumi_render::render(&scene, Options { dpi, area: Area::Trim }).map_err(|e| e.to_string())?;
        Ok(Picture { image, balloons })
    }
}
