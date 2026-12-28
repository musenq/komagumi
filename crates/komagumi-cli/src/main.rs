mod mcp;
mod work;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand};
use komagumi_core::compose::scene;
use komagumi_core::diagnostic::Severity;
use komagumi_core::edit::{ApplyError, Request, apply_request};
use komagumi_core::show::{PageView, show};
use komagumi_core::{Diagnostic, Project, arrange, lock};
use komagumi_render::{Area, Options, render};

use work::UsedFonts;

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
    Render(RenderArgs),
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
    /// AIから使うMCPサーバーを、標準入出力で動かす。触るのは作品フォルダ（-p）の中だけ
    Mcp,
}

#[derive(Args)]
struct RenderArgs {
    /// ページ番号。省略すると全ページ
    pages: Vec<u32>,
    /// 書き出し先のファイル（1ページのときだけ）。省略すると out/001.png など
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// 解像度。確認用は150、印刷用は350〜600が目安
    #[arg(long, default_value_t = 150.0, value_parser = dpi)]
    dpi: f32,
    /// 塗り足しまで含めて書き出す（印刷用）
    #[arg(long, conflicts_with = "panel")]
    bleed: bool,
    /// このIDのコマだけを描く（1ページのときだけ）
    #[arg(long, value_name = "ID")]
    panel: Option<String>,
    /// コマとフキダシのID、keepout の範囲を重ねる（確認用）
    #[arg(long)]
    ids: bool,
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
        Command::Render(args) => render_pages(root, args),
        Command::Export { pages, output, bleed } => export(root, pages, output, bleed),
        Command::Check { pages, json } => check(root, pages, json),
        Command::Show { page, json } => show_page(root, page, json),
        Command::Apply { page, edits, json, dry_run } => apply(root, page, &edits, json, dry_run),
        Command::Lock => record_fonts(root),
        Command::Format => {
            print!("{}", komagumi_core::FORMAT_GUIDE);
            Ok(true)
        }
        Command::Mcp => mcp::serve(root).map(|()| true),
    }?;
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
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

fn render_pages(root: &Path, args: RenderArgs) -> anyhow::Result<bool> {
    let RenderArgs { pages, output, dpi, bleed, panel, ids } = args;
    let (project, pages) = work::open(root, pages)?;
    if pages.len() > 1 && (output.is_some() || panel.is_some()) {
        bail!("--output と --panel は1ページだけ書き出すときに使えます");
    }
    let mut ok = true;
    let mut fonts = UsedFonts::default();
    for n in pages {
        let a = arrange(&project, &project.page(n)?)?;
        // IDの表示に使う書体は記録しない
        fonts.add(&a.fonts);
        let area = match &panel {
            Some(id) => Area::Rect(a.area_of(id)?),
            None if bleed => Area::Bleed,
            None => Area::Trim,
        };
        let scene = scene(a, ids)?;
        let result = render(&scene, Options { dpi, area })?;
        let path = output.clone().unwrap_or_else(|| {
            // 確認用の表示で、仕上がりの画像を上書きしない
            let panel = panel.as_ref().map(|p| format!("-{p}")).unwrap_or_default();
            root.join("out").join(format!("{n:03}{panel}{}.png", if ids { "-ids" } else { "" }))
        });
        work::create_parent(&path)?;
        result.save_png(&path)?;
        println!("{}（{}×{}px）", path.display(), result.width, result.height);
        print_diagnostics(n, &scene.diagnostics);
        ok &= work::complete(&scene.diagnostics);
    }
    fonts.record(root, false)?;
    Ok(ok)
}

fn export(root: &Path, pages: Vec<u32>, output: Option<PathBuf>, bleed: bool) -> anyhow::Result<bool> {
    let result = work::export(root, pages, output, bleed)?;
    for p in &result.pages {
        print_diagnostics(p.page, &p.diagnostics);
    }
    println!("{}（{}ページ）", result.path.display(), result.pages.len());
    Ok(result.complete)
}

fn check(root: &Path, pages: Vec<u32>, as_json: bool) -> anyhow::Result<bool> {
    let report = work::check(root, pages)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for p in &report.pages {
            print_diagnostics(p.page, &p.diagnostics);
        }
        println!("{}ページを検査しました（エラー{}件、注意{}件）", report.pages.len(), report.errors, report.warnings);
    }
    Ok(report.errors == 0)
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
            println!("{}", serde_json::to_string_pretty(&work::refusal(&project, page, &e))?);
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}

fn record_fonts(root: &Path) -> anyhow::Result<bool> {
    let (project, pages) = work::open(root, vec![])?;
    let mut fonts = UsedFonts::default();
    for n in pages {
        fonts.add(&arrange(&project, &project.page(n)?)?.fonts);
    }
    let changed = fonts.record(root, true)?;
    let path = root.join(lock::LOCK_FILE);
    println!("{} {}", path.display(), if changed { "を書き直しました" } else { "は変わっていません" });
    Ok(true)
}

fn new(dir: &Path) -> anyhow::Result<()> {
    work::create(dir)?;
    println!("{} に作品を作りました", dir.display());
    println!("次は: komagumi -p {} render 1", dir.display());
    Ok(())
}
