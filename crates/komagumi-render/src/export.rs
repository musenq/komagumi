//! 作品をファイルに書き出す。コマンド、MCP、編集画面のどれからも、これを使う。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use komagumi_core::diagnostic::Rule;
use komagumi_core::edit::version;
use komagumi_core::font::Fonts;
use komagumi_core::history::{self, Target};
use komagumi_core::manuscript::Direction;
use komagumi_core::{Diagnostic, Project, arrange, compose, lock};

use crate::pdf::{self, Pdf};
use crate::{Area, Error, Format, Options, print, save, write};

/// 書き出す形
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// 1冊のPDF
    Pdf {
        /// 絵を劣化させずに入れる
        lossless: bool,
    },
    /// 1ページずつの画像
    Pages { format: Format, dpi: f32 },
}

/// 書き出し方
#[derive(Debug, Clone, PartialEq)]
pub struct Export {
    pub kind: Kind,
    /// 塗り足しまで含める
    pub bleed: bool,
    /// 書き出し先のフォルダ
    pub folder: PathBuf,
    /// PDFのファイル。省略すると、フォルダの中の book.pdf
    pub file: Option<PathBuf>,
}

/// 書き出したもの
pub struct Exported {
    pub files: Vec<PathBuf>,
    pub pages: Vec<ExportedPage>,
}

pub struct ExportedPage {
    pub page: u32,
    /// 原稿の版
    pub version: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl Exported {
    /// 画像が全部そろっているか
    pub fn complete(&self) -> bool {
        self.pages.iter().all(|p| complete(&p.diagnostics))
    }
}

/// 画像が欠けたまま書き出していないか
pub fn complete(diagnostics: &[Diagnostic]) -> bool {
    !diagnostics.iter().any(|d| d.rule == Rule::ImageUnreadable)
}

/// 書き出しに使ったフォント（名前とハッシュ値）
#[derive(Default)]
pub struct UsedFonts(BTreeMap<String, String>);

impl UsedFonts {
    pub fn add(&mut self, fonts: &Fonts) {
        for f in &fonts.list {
            self.0.entry(f.name.clone()).or_insert_with(|| f.hash().into());
        }
    }

    /// `fonts.lock` に記録する。書き換えたら `true`
    pub fn record(&self, root: &Path, replace: bool) -> komagumi_core::Result<bool> {
        lock::update(root, self.0.iter().map(|(n, h)| (n.as_str(), h.as_str())), replace)
    }
}

/// 全部のページが使うフォントを、`fonts.lock` に記録し直す。書き換えたら `true`
pub fn record_fonts(project: &Project) -> komagumi_core::Result<bool> {
    let mut fonts = UsedFonts::default();
    for n in project.page_numbers()? {
        fonts.add(&arrange(project, &project.page(n)?)?.fonts);
    }
    fonts.record(&project.root, true)
}

/// 書き出すときの原稿を履歴に残す。直接書き換えたものも、元に戻せるようにするため
pub fn remember(root: &Path, pages: &[u32]) {
    history::remember(root, Target::Book);
    pages.iter().for_each(|n| history::remember(root, Target::Page(*n)));
}

/// 書き出すと、できるか置き換わるファイル
pub fn files(export: &Export, pages: &[u32]) -> Vec<PathBuf> {
    match export.kind {
        Kind::Pdf { .. } => vec![export.file.clone().unwrap_or_else(|| export.folder.join("book.pdf"))],
        Kind::Pages { format, .. } => {
            pages.iter().map(|n| export.folder.join(format!("{n:03}.{}", format.extension()))).collect()
        }
    }
}

/// `pages` を書き出す。1ページ終わるたびに、終わった数を `step` に渡す。`step` が `false` を返したらやめて、`None` を返す
pub fn export(
    project: &Project,
    pages: &[u32],
    export: &Export,
    mut step: impl FnMut(usize) -> bool,
) -> Result<Option<Exported>, Error> {
    let root = &project.root;
    remember(root, pages);
    let mut pdf = match export.kind {
        Kind::Pdf { lossless } => Some(Pdf::new(pdf::Options {
            title: project.book.title.clone(),
            rtl: project.book.page.direction == Direction::Rtl,
            bleed: export.bleed,
            lossless,
        })),
        Kind::Pages { .. } => None,
    };
    let files = files(export, pages);
    for folder in files.iter().filter_map(|f| f.parent()) {
        std::fs::create_dir_all(folder)
            .map_err(|e| Error::Save { path: folder.display().to_string(), message: e.to_string() })?;
    }
    let (mut fonts, mut done) = (UsedFonts::default(), vec![]);
    for (i, &page) in pages.iter().enumerate() {
        let source = project.page_source(page)?;
        let mut scene = compose(project, &project.parse_page(page, &source)?)?;
        fonts.add(&scene.fonts);
        let mut printing = export.bleed;
        if let Some(pdf) = &mut pdf {
            pdf.add_page(&scene)?;
        } else if let Kind::Pages { format, dpi } = export.kind {
            let area = if export.bleed { Area::Bleed } else { Area::Trim };
            save(&scene, Options { dpi, area }, &files[i], format)?;
            printing |= dpi >= print::MIN_DPI;
        }
        if printing {
            print::check(&mut scene);
        }
        done.push(ExportedPage { page, version: version(&source), diagnostics: scene.diagnostics });
        if !step(i + 1) {
            return Ok(None);
        }
    }
    if let Some(pdf) = pdf {
        write(&files[0], &pdf.finish()?)?;
    }
    fonts.record(root, false)?;
    Ok(Some(Exported { files, pages: done }))
}
