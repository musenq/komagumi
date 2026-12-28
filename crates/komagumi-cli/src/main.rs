use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use komagumi_core::diagnostic::{Rule, Severity};
use komagumi_core::edit::{ApplyError, Request, apply_request, version};
use komagumi_core::manuscript::Direction;
use komagumi_core::show::{PageView, show};
use komagumi_core::{Diagnostic, Project, Scene, arrange, compose, lock};
use komagumi_render::pdf::{self, Pdf};
use komagumi_render::{Options, render};
use serde_json::json;

/// AIと人が同じ原稿を扱えるマンガ組版ツール
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// 作品フォルダ
    #[arg(short, long, global = true, default_value = ".")]
    project: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 新しい作品フォルダを作る
    New { dir: PathBuf },
    /// ページをPNGに書き出す
    Render {
        /// ページ番号。省略すると全ページ
        pages: Vec<u32>,
        /// 書き出し先のファイル（1ページのときだけ）。省略すると out/001.png など
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// 解像度。確認用は150、印刷用は350〜600が目安
        #[arg(long, default_value_t = 150.0, value_parser = dpi)]
        dpi: f32,
        /// 塗り足しまで含めて書き出す（印刷用）
        #[arg(long)]
        bleed: bool,
    },
    /// 1冊のPDFに書き出す
    Export {
        /// ページ番号。省略すると全ページ
        pages: Vec<u32>,
        /// 書き出し先のファイル。省略すると out/book.pdf
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// 塗り足しまで含めて書き出す（印刷用）
        #[arg(long)]
        bleed: bool,
    },
    /// 原稿を検査する。エラーがあると終了コードが1になる
    Check {
        /// ページ番号。省略すると全ページ
        pages: Vec<u32>,
        /// JSONで出す
        #[arg(long)]
        json: bool,
    },
    /// ページの構造と、計算後の位置を表示する
    Show {
        page: u32,
        /// JSONで出す
        #[arg(long)]
        json: bool,
    },
    /// 編集命令（JSON）をまとめて適用する。1つでも失敗したら何も変えない
    Apply {
        page: u32,
        /// 編集命令のファイル。`-` で標準入力から読む
        edits: PathBuf,
        /// 結果をJSONで出す
        #[arg(long)]
        json: bool,
        /// 確かめるだけで、原稿を書き換えない
        #[arg(long)]
        dry_run: bool,
    },
    /// 今のフォントを fonts.lock に記録し直す
    Lock,
    /// 原稿の書き方を表示する
    Format,
}

fn dpi(s: &str) -> Result<f32, String> {
    match s.parse::<f32>() {
        Ok(v) if (10.0..=2400.0).contains(&v) => Ok(v),
        _ => Err("10〜2400の数で指定してください".into()),
    }
}

fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    let root = &cli.project;
    let ok = match cli.command {
        Command::New { dir } => new(&dir).map(|()| true),
        Command::Render { pages, output, dpi, bleed } => render_pages(root, pages, output, Options { dpi, bleed }),
        Command::Export { pages, output, bleed } => export(root, pages, output, bleed),
        Command::Check { pages, json } => check(root, pages, json),
        Command::Show { page, json } => show_page(root, page, json),
        Command::Apply { page, edits, json, dry_run } => apply(root, page, &edits, json, dry_run),
        Command::Lock => record_fonts(root),
        Command::Format => {
            print!("{}", komagumi_core::FORMAT_GUIDE);
            Ok(true)
        }
    }?;
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// 作品を開き、対象のページ番号を決める
fn open(root: &Path, pages: Vec<u32>) -> anyhow::Result<(Project, Vec<u32>)> {
    let project = Project::open(root)?;
    let pages = if pages.is_empty() { project.page_numbers()? } else { pages };
    if pages.is_empty() {
        bail!("pages フォルダにページがありません");
    }
    Ok((project, pages))
}

fn print_diagnostics(page: u32, diagnostics: &[Diagnostic]) {
    for d in diagnostics {
        let label = match d.severity {
            Severity::Error => "エラー",
            Severity::Warning => "注意",
        };
        eprintln!("{label}: {page}ページ {d}");
    }
}

fn create_parent(path: &Path) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("{} を作れません", dir.display()))?;
    }
    Ok(())
}

/// 書き出しに使ったフォント（名前とハッシュ値）
#[derive(Default)]
struct UsedFonts(BTreeMap<String, String>);

impl UsedFonts {
    fn add(&mut self, scene: &Scene) {
        for f in &scene.fonts.list {
            self.0.entry(f.name.clone()).or_insert_with(|| f.hash().into());
        }
    }

    fn record(&self, root: &Path, replace: bool) -> anyhow::Result<bool> {
        Ok(lock::update(root, self.0.iter().map(|(n, h)| (n.as_str(), h.as_str())), replace)?)
    }
}

/// 画像が欠けたまま書き出していないか
fn complete(scene: &Scene) -> bool {
    !scene.diagnostics.iter().any(|d| d.rule == Rule::ImageUnreadable)
}

fn render_pages(root: &Path, pages: Vec<u32>, output: Option<PathBuf>, options: Options) -> anyhow::Result<bool> {
    let (project, pages) = open(root, pages)?;
    if output.is_some() && pages.len() > 1 {
        bail!("--output は1ページだけ書き出すときに使えます");
    }
    let mut ok = true;
    let mut fonts = UsedFonts::default();
    for n in pages {
        let scene = compose(&project, &project.page(n)?)?;
        let result = render(&scene, options)?;
        let path = output.clone().unwrap_or_else(|| root.join("out").join(format!("{n:03}.png")));
        create_parent(&path)?;
        result.save_png(&path)?;
        println!("{}（{}×{}px）", path.display(), result.width, result.height);
        print_diagnostics(n, &scene.diagnostics);
        ok &= complete(&scene);
        fonts.add(&scene);
    }
    fonts.record(root, false)?;
    Ok(ok)
}

fn export(root: &Path, pages: Vec<u32>, output: Option<PathBuf>, bleed: bool) -> anyhow::Result<bool> {
    let (project, pages) = open(root, pages)?;
    let rtl = project.book.page.direction == Direction::Rtl;
    let mut pdf = Pdf::new(pdf::Options { title: project.book.title.clone(), rtl, bleed });
    let mut ok = true;
    let mut fonts = UsedFonts::default();
    for &n in &pages {
        let scene = compose(&project, &project.page(n)?)?;
        pdf.add_page(&scene)?;
        print_diagnostics(n, &scene.diagnostics);
        ok &= complete(&scene);
        fonts.add(&scene);
    }
    let path = output.unwrap_or_else(|| root.join("out").join("book.pdf"));
    create_parent(&path)?;
    std::fs::write(&path, pdf.finish()?).with_context(|| format!("{} に書けません", path.display()))?;
    println!("{}（{}ページ）", path.display(), pages.len());
    fonts.record(root, false)?;
    Ok(ok)
}

fn check(root: &Path, pages: Vec<u32>, as_json: bool) -> anyhow::Result<bool> {
    let (project, pages) = open(root, pages)?;
    let mut views = Vec::new();
    let (mut errors, mut warnings) = (0, 0);
    for n in pages {
        // 読めないページがあっても、残りのページを調べる
        let source = project.page_source(n);
        let version = source.as_ref().ok().map(|s| version(s));
        let result = source.and_then(|s| project.parse_page(n, &s)).and_then(|p| arrange(&project, &p));
        let diagnostics = match result {
            Ok(a) => a.diagnostics,
            Err(e) => vec![Diagnostic::new(
                Rule::InvalidManuscript,
                "page",
                e.to_string(),
                "komagumi format で書き方を確かめてください",
            )],
        };
        let failed = diagnostics.iter().filter(|d| d.severity == Severity::Error).count();
        errors += failed;
        warnings += diagnostics.len() - failed;
        if !as_json {
            print_diagnostics(n, &diagnostics);
        }
        views.push(json!({ "page": n, "version": version, "diagnostics": diagnostics }));
    }
    if as_json {
        let result = json!({ "errors": errors, "warnings": warnings, "pages": views });
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        println!("{}ページを検査しました（エラー{errors}件、注意{warnings}件）", views.len());
    }
    Ok(errors == 0)
}

fn show_page(root: &Path, page: u32, as_json: bool) -> anyhow::Result<bool> {
    let project = Project::open(root)?;
    let view = show(&project, page, &project.page_source(page)?)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&view)?);
    } else {
        print_view(&view);
    }
    Ok(true)
}

fn print_view(v: &PageView) {
    println!("{}ページ {}×{}mm（版 {}）", v.page, v.size[0], v.size[1], v.version);
    for p in &v.panels {
        let [l, t, r, b] = p.frame;
        print!("コマ {} [{l:.1}, {t:.1}]〜[{r:.1}, {b:.1}]", p.id);
        match &p.image {
            Some(i) => println!(" {}（約{}dpi）", i.path, i.dpi),
            None => println!(" 画像なし"),
        }
        for b in v.balloons.iter().filter(|b| b.panel == p.id) {
            println!(
                "  {} {} 中心[{:.1}, {:.1}] 大きさ{:.1}×{:.1} {}級 「{}」",
                b.id,
                b.shape,
                b.center[0],
                b.center[1],
                b.size[0],
                b.size[1],
                b.font_size,
                b.lines.join("／")
            );
        }
    }
    print_diagnostics(v.page, &v.diagnostics);
}

fn apply(root: &Path, page: u32, edits: &Path, as_json: bool, dry_run: bool) -> anyhow::Result<bool> {
    let project = Project::open(root)?;
    let body = if edits == Path::new("-") {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).context("標準入力を読めません")?;
        s
    } else {
        std::fs::read_to_string(edits).with_context(|| format!("{} を読めません", edits.display()))?
    };
    let request: Result<Request, _> = serde_json::from_str(&body);
    let result = match &request {
        Ok(request) => apply_request(&project, page, request, dry_run),
        Err(e) => Err(ApplyError::Failed(komagumi_core::Error::Edit(format!(
            "編集命令を読めません: {e}。{{ \"version\": \"…\", \"edits\": [ … ] }} の形で書いてください"
        )))),
    };
    match result {
        Ok(source) => {
            let view = show(&project, page, &source)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&view)?);
            } else {
                let done = if dry_run {
                    "編集できます（まだ書き換えていません）"
                } else {
                    "書き換えました"
                };
                println!("{} を{done}。版は {} です", project.page_path(page).display(), view.version);
                print_diagnostics(page, &view.diagnostics);
            }
            Ok(true)
        }
        Err(e) if as_json => {
            // 版が違ったときは、すぐ編集し直せるように今の内容も返す
            let (kind, current) = match &e {
                ApplyError::Stale { current, .. } => ("stale-version", show(&project, page, current).ok()),
                ApplyError::Failed(_) => ("invalid-edit", None),
            };
            let result = json!({ "error": { "kind": kind, "message": e.to_string() }, "current": current });
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}

fn record_fonts(root: &Path) -> anyhow::Result<bool> {
    let (project, pages) = open(root, vec![])?;
    let mut fonts = UsedFonts::default();
    for n in pages {
        fonts.add(&compose(&project, &project.page(n)?)?);
    }
    let changed = fonts.record(root, true)?;
    let path = root.join(lock::LOCK_FILE);
    println!("{} {}", path.display(), if changed { "を書き直しました" } else { "は変わっていません" });
    Ok(true)
}

const BOOK: &str = r#"schema = 1
title = "新しい作品"

[page]
size = [182, 257]        # B5
bleed = 3
direction = "rtl"

[styles.normal]
font = "antique"
size = 20

[styles.shout]
font = "gothic"
size = 28
line_height = 1.25
"#;

const PAGE: &str = r#"schema = 1

[layout]
rows = [
  { height = 3, panels = ["p1"], slant = 8 },
  { height = 2, panels = ["p2", "p3"] },
]

[[panel]]
id = "p1"
# image = "assets/cut01.png"

[[panel]]
id = "p2"

[[panel]]
id = "p3"

[[balloon]]
id = "b1"
panel = "p1"
at = [0.75, 0.40]
tail_to = [0.45, 0.70]
text = """
ここに
セリフを
書きます。"""
"#;

const GUIDE: &str = "# マンガの原稿\n\n\
komagumi の作品フォルダ。`komagumi format` で原稿の書き方を確認してから `pages/` を編集する。\n\
編集したら `komagumi check` で検査し、`komagumi render <ページ番号>` で描いて `out/` の画像を目で確かめる。\n";

fn new(dir: &Path) -> anyhow::Result<()> {
    if dir.join(komagumi_core::manuscript::BOOK_FILE).exists() {
        bail!("{} には、すでに作品があります", dir.display());
    }
    for d in ["pages", "assets"] {
        let d = dir.join(d);
        std::fs::create_dir_all(&d).with_context(|| format!("{} を作れません", d.display()))?;
    }
    for (name, body) in [
        ("komagumi.toml", BOOK),
        ("pages/001.toml", PAGE),
        ("AGENTS.md", GUIDE),
        ("CLAUDE.md", "@AGENTS.md\n"),
        (".gitignore", "out/\n"),
    ] {
        let path = dir.join(name);
        // 既にあるファイルは書き換えない
        if !path.exists() {
            std::fs::write(&path, body).with_context(|| format!("{} に書けません", path.display()))?;
        }
    }
    println!("{} に作品を作りました", dir.display());
    println!("次は: komagumi -p {} render 1", dir.display());
    Ok(())
}
