mod mcp;
mod work;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand};
use komagumi_core::compose::Guides;
use komagumi_core::diagnostic::{Rule, Severity};
use komagumi_core::edit::{ApplyError, Request, apply_request, version};
use komagumi_core::edit_book::apply_book_request;
use komagumi_core::history::{self, Step, Target};
use komagumi_core::manuscript::{BOOK_FILE, Language, Side};
use komagumi_core::pages::{Rearranged, move_page, remove_pages};
use komagumi_core::protect::set_locked;
use komagumi_core::show::{BalloonView, PageView, show};
use komagumi_core::{Diagnostic, Project, lines, lock, schema, starter};
use komagumi_render::export::{Export, Recipient};
use komagumi_render::tone::Tone;
use komagumi_render::{Format, save};
use serde::de::DeserializeOwned;

use komagumi_render::export::record_fonts as record;
use work::{At, Drawing, Kind, UsedFonts};

/// AIと人が同じ原稿を扱えるマンガ組版ツール
#[derive(Parser)]
#[command(name = "komagumi", version, about)]
struct Cli {
    /// 作品フォルダ
    #[arg(short, long, global = true, default_value = ".")]
    project: PathBuf,
    /// 英語版（en）を対象に操作する（省略時は元の言語版）
    #[arg(long, global = true, value_parser = ["ja", "en"])]
    edition: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 新しい作品フォルダを作成する
    New {
        /// 作成先のフォルダ
        dir: PathBuf,
        /// 作品の言語（ja: 日本語、en: 英語／横書き・左開き・アメコミ判）
        #[arg(long, default_value = "ja", value_parser = ["ja", "en"])]
        language: String,
    },
    /// ページを画像（PNG / JPEG / WebP / レイヤー分けPSD）として書き出す
    Render(RenderArgs),
    /// 全ページを見開き形式で1枚の画像に並べて書き出す（構成確認用）
    Overview {
        /// 対象のページ番号（省略時は全ページ）
        pages: Vec<u32>,
        /// 出力先のファイルパス（省略時は out/overview.png）
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// 出力解像度（dpi）
        #[arg(long, default_value_t = 60.0, value_parser = dpi)]
        dpi: f32,
        /// 1ページ目の配置側（右開きでは right で1-2、left で2-3が見開き。省略時は作品設定）
        #[arg(long, value_enum)]
        first_side: Option<FirstSide>,
    },
    /// 1冊のPDF、電子書籍（EPUB）、または印刷所入稿用データを書き出す
    Export(ExportArgs),
    /// 原稿を自動検査する（エラーがあると終了コード 1 を返す）
    Check {
        /// 対象のページ番号（省略時は全ページ）
        pages: Vec<u32>,
        /// 印刷・製本向けのチェックも行う（のど側の断ち切り、余白へのセリフはみ出し、ページ数、モノクロ解像度）
        #[arg(long)]
        print: bool,
        /// 結果をJSON形式で出力する
        #[arg(long)]
        json: bool,
    },
    /// 新しいページを追加する（既存ページは上書きしない）
    Add {
        /// 追加するページ番号（省略時は末尾に追加）
        page: Option<u32>,
        /// 読み込む原稿ファイル（TOML）。`-` で標準入力から読み込む（省略時はテンプレート）
        #[arg(long)]
        from: Option<PathBuf>,
    },
    /// ページを指定位置に移動し、間のページ番号を振り直す
    Move {
        /// 移動元のページ番号
        page: u32,
        /// 移動先のページ番号
        to: u32,
    },
    /// ページを削除し、後続のページ番号を詰める（komagumi undo pages で復元可能）
    Remove {
        /// 削除するページ番号
        #[arg(required = true)]
        pages: Vec<u32>,
    },
    /// ページに編集ロックをかける（完成済みページの誤編集・削除を防止）
    Protect {
        /// 対象のページ番号
        #[arg(required = true)]
        pages: Vec<u32>,
        /// ロックを解除する
        #[arg(long)]
        off: bool,
    },
    /// ページの構成と計算後のレイアウト座標を表示する
    Show {
        /// ページ番号（`book` で komagumi.toml を表示）
        page: Target,
        /// JSON形式で出力する
        #[arg(long)]
        json: bool,
    },
    /// 全ページのセリフを読む順に一覧表示する
    Lines {
        /// 対象のページ番号（省略時は全ページ）
        pages: Vec<u32>,
        /// 指定した文字列を含むセリフのみ表示する（ルビと改行を無視して検索）
        #[arg(long, value_name = "文字列")]
        find: Option<String>,
        /// JSON形式で出力する
        #[arg(long)]
        json: bool,
    },
    /// 全ページのセリフ内の語句を一括置換する（ルビ付きの語句はルビごと置換）
    Replace {
        /// 検索する文字列
        from: String,
        /// 置換後の文字列（"" で削除）
        to: String,
        /// 対象のページ番号（省略時は全ページ）
        pages: Vec<u32>,
        /// 変更内容を確認するだけで原稿は書き換えない
        #[arg(long)]
        dry_run: bool,
    },
    /// 編集コマンド（JSON）を一括適用する（1件でも失敗すると全体をロールバック）
    Apply {
        /// ページ番号（`book` で komagumi.toml を対象）
        page: Target,
        /// 編集コマンドのJSONファイル（`-` で標準入力から読み込む）
        edits: PathBuf,
        /// 結果をJSON形式で出力する
        #[arg(long)]
        json: bool,
        /// 検証のみで原稿は書き換えない
        #[arg(long)]
        dry_run: bool,
    },
    /// 直前の編集を1つ元に戻す
    Undo {
        /// 対象（ページ番号、`book`、`pages`）。省略時は最後に編集した対象
        page: Option<Target>,
        /// 指定した版へ戻す（版は komagumi history で確認）
        #[arg(long, value_name = "版", requires = "page")]
        to: Option<String>,
    },
    /// 元に戻した編集を1つやり直す
    Redo {
        /// 対象（ページ番号、`book`、`pages`）。省略時は最後に元に戻した対象
        page: Option<Target>,
    },
    /// 編集履歴を新しい順に表示する
    History {
        /// 対象（ページ番号、`book`、`pages`）。省略時は作品全体
        page: Option<Target>,
        /// JSON形式で出力する
        #[arg(long)]
        json: bool,
    },
    /// 現在使用しているフォントを fonts.lock に記録し直す
    Lock,
    /// 原稿フォーマットの解説を表示する
    Format,
    /// 原稿フォーマットのJSON Schemaを出力する（エディタ補完・バリデーション用）
    Schema {
        /// page は pages/ のページ原稿、book は komagumi.toml
        #[arg(value_enum, default_value = "page")]
        kind: SchemaKind,
    },
    /// AIクライアント向けのMCPサーバーを標準入出力で起動する（操作対象は -p の作品フォルダ内のみ）
    Mcp,
}

#[derive(Args)]
struct ExportArgs {
    /// 対象のページ番号（省略時は全ページ）
    pages: Vec<u32>,
    /// 提出先プリセット（形式・解像度・塗り足し・隠しノンブルを一括設定。out/print-mono 等に出力）
    #[arg(long = "for", value_enum, value_name = "提出先",
        conflicts_with_all = ["format", "bleed", "marks", "hidden_numbers", "color", "dpi", "lossless", "height"])]
    recipient: Option<To>,
    /// 出力形式（省略時は -o の拡張子から自動判定、既定は pdf）
    #[arg(short, long, value_enum)]
    format: Option<BookFormat>,
    /// 出力ファイルパス（pdf / epub のみ。省略時は out/book.pdf または out/book.epub）
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// 塗り足しを含めて書き出す（印刷用）
    #[arg(long)]
    bleed: bool,
    /// トンボを付ける（印刷用・塗り足しも自動的に含まれる）
    #[arg(long)]
    marks: bool,
    /// ページ番号が非表示のページに隠しノンブルを入れる（印刷用。ファイル名もノンブル基準になり out/print に出力）
    #[arg(long)]
    hidden_numbers: bool,
    /// カラーモード（gray: グレースケール、bw: モノクロ2値・網点化。bw は600dpi以上を推奨）
    #[arg(long, value_enum)]
    color: Option<Ink>,
    /// 画像の解像度（dpi。省略時は 150、psd / psd-flat は 350）
    #[arg(long, value_parser = dpi)]
    dpi: Option<f32>,
    /// 画像を無劣化で埋め込む（省略時は高画質JPEGで圧縮）
    #[arg(long)]
    lossless: bool,
    /// 電子書籍のページ画像の高さ（px。省略時は 2560）
    #[arg(long, value_name = "PX")]
    height: Option<u32>,
}

#[derive(Args)]
struct RenderArgs {
    /// 対象のページ番号（省略時は全ページ）
    pages: Vec<u32>,
    /// 出力ファイルパス（1ページ指定時のみ。省略時は out/001.png 等）
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// 画像形式（省略時は --output の拡張子または PNG。webp は可逆圧縮、psd はレイヤー分け）
    #[arg(long, value_enum)]
    format: Option<ImageFormat>,
    /// 解像度（dpi。確認用は 150、印刷用は 350〜600 が目安。省略時は 150、psd は 350）
    #[arg(long, value_parser = dpi)]
    dpi: Option<f32>,
    /// 塗り足しを含めて書き出す（印刷用）
    #[arg(long, conflicts_with = "panel")]
    bleed: bool,
    /// 指定したIDのコマのみ拡大描画する（1ページ指定時のみ）
    #[arg(long, value_name = "ID")]
    panel: Option<String>,
    /// コマ・フキダシのIDと保護領域（keepout）を重ねて表示する（確認用）
    #[arg(long)]
    ids: bool,
    /// コマごとに at の座標グリッド（0.1刻み）を重ねて表示する（確認用）
    #[arg(long)]
    grid: bool,
    /// 印刷・製本時の安全領域（仕上がりから5mm、のど側10mm内側）を重ねて表示する（確認用）
    #[arg(long)]
    safe: bool,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum ImageFormat {
    Png,
    #[value(alias = "jpg")]
    Jpeg,
    Webp,
    Psd,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum FirstSide {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
enum BookFormat {
    Pdf,
    /// 固定レイアウトの電子書籍
    Epub,
    /// 1ページずつの画像
    Png,
    #[value(alias = "jpg")]
    Jpeg,
    Webp,
    /// レイヤー分け
    Psd,
    /// レイヤーを1枚にまとめたPSD。印刷所に出すときに使う
    PsdFlat,
}

impl BookFormat {
    /// 1ページずつの画像なら、その形式
    fn image(self) -> Option<Format> {
        match self {
            Self::Pdf | Self::Epub => None,
            Self::Png => Some(Format::Png),
            Self::Jpeg => Some(Format::Jpeg),
            Self::Webp => Some(Format::Webp),
            Self::Psd => Some(Format::Psd),
            Self::PsdFlat => Some(Format::PsdFlat),
        }
    }
}

/// 提出先
#[derive(Clone, Copy, clap::ValueEnum)]
enum To {
    /// 印刷所入稿（モノクロ本文：600dpi グレースケールPSD）
    PrintMono,
    /// 印刷所入稿（カラー本文：350dpi PSD）
    PrintColor,
    /// Amazon KDP ペーパーバック（1冊のPDF）
    Kdp,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Ink {
    Gray,
    Bw,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum SchemaKind {
    Page,
    Book,
}

fn dpi(s: &str) -> Result<f32, String> {
    match s.parse::<f32>() {
        Ok(v) if (10.0..=2400.0).contains(&v) => Ok(v),
        _ => Err("10〜2400の数で指定してください".into()),
    }
}

fn main() -> anyhow::Result<ExitCode> {
    komagumi_core::locale::start();
    let cli = Cli::parse();
    let root = &cli.project;
    let at = At { root, edition: cli.edition.as_deref().map(language) };
    let ok = match cli.command {
        Command::New { dir, language } => new(&dir, &language).map(|()| true),
        Command::Render(args) => render_pages(at, args),
        Command::Overview { pages, output, dpi, first_side } => overview(at, pages, output, dpi, first_side),
        Command::Export(args) => export(at, args),
        Command::Check { pages, print, json } => check(at, pages, print, json),
        Command::Add { page, from } => add(root, page, from.as_deref()),
        Command::Move { page, to } => {
            Ok(rearranged(&move_page(&Project::open(root)?, page, to, None)?, &format!("{page}ページを移動しました")))
        }
        Command::Remove { pages } => {
            let done = remove_pages(&Project::open(root)?, &pages, None)?;
            Ok(rearranged(&done, "ページを削除しました"))
        }
        Command::Protect { pages, off } => protect(root, &pages, !off),
        Command::Show { page: Target::Book, json } => show_book(root, json),
        Command::Show { page: Target::Pages, .. } | Command::Apply { page: Target::Pages, .. } => {
            bail!(
                "ページ番号または book を指定してください。ページ構成を変更するには komagumi move / remove を使用します"
            )
        }
        Command::Show { page: Target::Page(n), json } => show_page(at, n, json),
        Command::Lines { pages, find, json } => show_lines(at, pages, find.as_deref(), json),
        Command::Replace { from, to, pages, dry_run } => replace_lines(at, &from, &to, pages, dry_run),
        Command::Apply { page, edits, json, dry_run } => apply(at, page, &edits, json, dry_run),
        Command::Undo { page, to } => {
            let target = page.or_else(|| history::last_edited(root)).context("元に戻せる編集がありません")?;
            travel(root, target, to.as_deref().map_or(Step::Undo, Step::To))
        }
        Command::Redo { page } => {
            let target = page.or_else(|| history::last_undone(root)).context("やり直せる編集がありません")?;
            travel(root, target, Step::Redo)
        }
        Command::History { page, json } => show_history(root, page, json),
        Command::Lock => record_fonts(root),
        Command::Format => {
            print!("{}", komagumi_core::FORMAT_GUIDE);
            Ok(true)
        }
        Command::Schema { kind } => {
            let schema = match kind {
                SchemaKind::Page => schema::page(),
                SchemaKind::Book => schema::book(),
            };
            println!("{}", serde_json::to_string_pretty(&schema)?);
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
            Severity::Warning => "警告",
        };
        eprintln!("{label}: {page}ページ {d}");
    }
}

fn render_pages(at: At, args: RenderArgs) -> anyhow::Result<bool> {
    let root = at.root;
    let RenderArgs { pages, output, format, dpi, bleed, panel, ids, grid, safe } = args;
    let format = match format {
        Some(ImageFormat::Png) => Format::Png,
        Some(ImageFormat::Jpeg) => Format::Jpeg,
        Some(ImageFormat::Webp) => Format::Webp,
        Some(ImageFormat::Psd) => Format::Psd,
        None => output.as_deref().and_then(Format::of).unwrap_or(Format::Png),
    };
    let dpi = dpi.unwrap_or(format.usual_dpi());
    let (project, pages) = work::open(at, pages)?;
    work::remember(root, &pages);
    if pages.len() > 1 && (output.is_some() || panel.is_some()) {
        bail!("--output と --panel は1ページだけ書き出すときに使えます");
    }
    let mut ok = true;
    let mut fonts = UsedFonts::default();
    let how = Drawing { dpi, bleed, panel, guides: Guides { ids, grid, safe } };
    for n in pages {
        let (scene, options) = how.plan(&project, &project.page(n)?, &mut fonts)?;
        let path = output.clone().unwrap_or_else(|| {
            // 確認用の表示で、仕上がりの画像を上書きしない
            let panel = how.panel.as_ref().map(|p| format!("-{p}")).unwrap_or_default();
            let guides = [(ids, "-ids"), (grid, "-grid"), (safe, "-safe")];
            let guides = guides.map(|(on, name)| if on { name } else { "" }).concat();
            project.out().join(format!("{n:03}{panel}{guides}.{}", format.extension()))
        });
        work::create_parent(&path)?;
        let [width, height] = save(&scene, options, &path, format)?;
        println!("{}（{width}×{height}px）", path.display());
        print_diagnostics(n, &scene.diagnostics);
        ok &= work::complete(&scene.diagnostics);
    }
    fonts.record(root, false)?;
    Ok(ok)
}

fn overview(
    at: At,
    pages: Vec<u32>,
    output: Option<PathBuf>,
    dpi: f32,
    first_side: Option<FirstSide>,
) -> anyhow::Result<bool> {
    let first_side = first_side.map(|side| match side {
        FirstSide::Left => Side::Left,
        FirstSide::Right => Side::Right,
    });
    let result = work::overview(at, pages, first_side, |_| dpi)?;
    let path = match output {
        Some(path) => path,
        None => at.project()?.out().join("overview.png"),
    };
    work::create_parent(&path)?;
    result.image.save_png(&path)?;
    // 流れを見るためのものなので、絵が欠けたことだけを知らせる。ほかは check で調べる
    let mut ok = true;
    for p in &result.pages {
        let missing: Vec<_> = p.diagnostics.iter().filter(|d| d.rule == Rule::ImageUnreadable).cloned().collect();
        print_diagnostics(p.page, &missing);
        ok &= missing.is_empty();
    }
    println!("{}（{}ページ、{}×{}px）", path.display(), result.pages.len(), result.image.width, result.image.height);
    Ok(ok)
}

fn export(at: At, args: ExportArgs) -> anyhow::Result<bool> {
    let ExportArgs { pages, recipient, format, output, bleed, marks, hidden_numbers, color, dpi, lossless, height } =
        args;
    let out = at.project()?.out();
    let mut how = if let Some(to) = recipient {
        let to = match to {
            To::PrintMono => Recipient::PrintMono,
            To::PrintColor => Recipient::PrintColor,
            To::Kdp => Recipient::Kdp,
        };
        Export::to(to, &out)
    } else {
        let named = output.as_ref().and_then(|o| o.extension()).is_some_and(|e| e.eq_ignore_ascii_case("epub"));
        let format = format.unwrap_or(if named { BookFormat::Epub } else { BookFormat::Pdf });
        let tone = match color {
            None => Tone::Full,
            Some(Ink::Gray) => Tone::Gray,
            Some(Ink::Bw) => Tone::Bw,
        };
        let kind = match format.image() {
            Some(format) => work::image_kind(format, dpi, lossless, height)?,
            None if dpi.is_some() => {
                bail!("--dpi は画像形式（png 等）でのみ指定できます。電子書籍の解像度は --height で指定してください")
            }
            None => work::book_kind(format == BookFormat::Epub, lossless, height)?,
        };
        work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
    };
    if output.is_some() && matches!(how.kind, Kind::Pages { .. }) {
        bail!("--output は1冊にまとめる形式（pdf / epub）でのみ指定できます");
    }
    how.file = output;
    let result = work::export(at, pages, how)?;
    for p in &result.pages {
        print_diagnostics(p.page, &p.diagnostics);
    }
    result.notes.iter().for_each(|n| eprintln!("{n}"));
    match &result.files[..] {
        [file] => println!("{}（{}ページ）", file.display(), result.pages.len()),
        files => files.iter().for_each(|f| println!("{}", f.display())),
    }
    Ok(result.complete())
}

fn check(at: At, pages: Vec<u32>, print: bool, as_json: bool) -> anyhow::Result<bool> {
    let report = work::check(at, pages, print)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        for p in &report.pages {
            print_diagnostics(p.page, &p.diagnostics);
        }
        println!("{}ページを検査しました（エラー{}件、警告{}件）", report.pages.len(), report.errors, report.warnings);
    }
    Ok(report.errors == 0)
}

fn protect(root: &Path, pages: &[u32], on: bool) -> anyhow::Result<bool> {
    let project = Project::open(root)?;
    for page in pages {
        match (set_locked(&project, *page, on)?, on) {
            (true, true) => {
                println!("{page}ページに編集ロックをかけました。解除するには: komagumi protect {page} --off");
            }
            (true, false) => println!("{page}ページの編集ロックを解除しました"),
            (false, true) => println!("{page}ページは既にロックされています"),
            (false, false) => println!("{page}ページはロックされていません"),
        }
    }
    Ok(true)
}

fn show_page(at: At, page: u32, as_json: bool) -> anyhow::Result<bool> {
    let project = at.project()?;
    let view = show(&project, page, &project.page_source(page)?)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&view)?);
    } else {
        print_view(&view);
    }
    Ok(true)
}

fn show_book(root: &Path, as_json: bool) -> anyhow::Result<bool> {
    let source = work::read_book(root)?;
    let view = work::book_view(root, &source);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&view)?);
    } else {
        println!("# 版 {}\n{source}", version(&source));
    }
    Ok(view["error"].is_null())
}

/// 改行を「／」にして、1行にする
fn one_line(text: &str) -> String {
    text.trim().replace('\n', "／")
}

fn show_lines(at: At, pages: Vec<u32>, find: Option<&str>, as_json: bool) -> anyhow::Result<bool> {
    let (project, pages) = work::open(at, pages)?;
    let found = lines::lines(&project, &pages, find)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&found)?);
        return Ok(true);
    }
    for page in found.iter().filter(|p| !p.lines.is_empty()) {
        println!("{}ページ", page.page);
        for l in &page.lines {
            println!("  {} {}", l.target, if l.text.is_empty() { "（未翻訳）".into() } else { one_line(&l.text) });
            l.original.iter().for_each(|o| println!("    原文: {}", one_line(o)));
        }
    }
    let count: usize = found.iter().map(|p| p.lines.len()).sum();
    println!("セリフ{count}個（{}ページ）", found.iter().filter(|p| !p.lines.is_empty()).count());
    Ok(true)
}

fn replace_lines(at: At, from: &str, to: &str, pages: Vec<u32>, dry_run: bool) -> anyhow::Result<bool> {
    let (project, pages) = work::open(at, pages)?;
    let done = lines::replace(&project, &pages, from, to, dry_run)?;
    for (page, c) in done.pages.iter().flat_map(|r| r.changes.iter().map(move |c| (r.page, c))) {
        println!("{page}ページ {}\n  {}\n  → {}", c.target, one_line(&c.before), one_line(&c.after));
    }
    if !done.locked.is_empty() {
        let pages = done.locked.iter().map(u32::to_string).collect::<Vec<_>>().join("、");
        println!("{pages}ページにも該当箇所がありますが、編集ロック中のためスキップしました");
    }
    let count: usize = done.pages.iter().flat_map(|r| &r.changes).map(|c| c.count).sum();
    match (count, dry_run) {
        (0, _) if !done.locked.is_empty() => {}
        (0, _) => println!("「{from}」は見つかりませんでした"),
        (_, true) => println!("{count}か所を置換予定です（dry-runのため原稿は変更していません）"),
        (_, false) => {
            println!("{count}か所を置換しました");
            let pages = done.pages.iter().map(|r| format!("komagumi undo {}", r.page)).collect::<Vec<_>>();
            println!("元に戻すにはページごとに実行してください: {}", pages.join("、"));
        }
    }
    Ok(true)
}

fn add(root: &Path, page: Option<u32>, from: Option<&Path>) -> anyhow::Result<bool> {
    let source = from.map(read_input).transpose()?;
    let (project, page) = work::add_page(root, page, source.as_deref())?;
    println!("{} を作成しました", project.page_path(page).display());
    Ok(true)
}

fn rearranged(done: &Rearranged, what: &str) -> bool {
    println!("{what}（全{}ページ）", done.pages.len());
    done.renumbered.iter().for_each(|[from, to]| println!("  {from}ページ → {to}ページ"));
    println!("{STALE_IMAGES}");
    println!("元に戻すには: komagumi undo pages");
    true
}

/// 並びを変えたあとの案内
const STALE_IMAGES: &str = "out/ の画像やPDFは変更前の構成のままです。必要に応じて書き出し直してください";

/// ファイルか、`-` なら標準入力を読む
fn read_input(path: &Path) -> anyhow::Result<String> {
    if path == Path::new("-") {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).context("標準入力を読めません")?;
        return Ok(s);
    }
    std::fs::read_to_string(path).with_context(|| format!("{} を読めません", path.display()))
}

fn request<E: DeserializeOwned>(body: &str) -> Result<Request<E>, ApplyError> {
    serde_json::from_str(body).map_err(|e| {
        ApplyError::Failed(komagumi_core::Error::Edit(format!(
            "編集コマンドのJSONを読み込めません: {e}。{{ \"version\": \"…\", \"edits\": [ … ] }} の形式で指定してください"
        )))
    })
}

fn print_balloon(b: &BalloonView) {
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

fn print_view(v: &PageView) {
    let facing = v.facing.map(|n| format!("、向かいは{n}ページ")).unwrap_or_default();
    let locked = if v.locked { "、編集ロック中" } else { "" };
    let edition = if v.edition.is_some() { "の英語版" } else { "" };
    println!("{}ページ{edition} {}×{}mm{facing}{locked}（版 {}）", v.page, v.size[0], v.size[1], v.version);
    for p in &v.panels {
        let [l, t, r, b] = p.frame;
        print!("コマ {} [{l:.1}, {t:.1}]〜[{r:.1}, {b:.1}]", p.id);
        match (&p.image, &p.joined) {
            (_, Some(j)) if j.continues => println!(" {}ページのコマ {} からの見開き連結", j.page, j.panel),
            (Some(i), joined) => {
                let to = joined.as_ref().map(|j| format!("、{}ページのコマ {} に連結", j.page, j.panel));
                println!(" {}（約{}dpi{}）", i.path, i.dpi, to.unwrap_or_default());
            }
            (None, _) => println!(" 画像なし"),
        }
        if let Some(c) = &p.cutout {
            let [x, y] = c.at;
            println!("  飛び出し画像 {} 中心[{x:.2}, {y:.2}] 高さ{:.2}（約{}dpi）", c.path, c.height, c.dpi);
        }
        v.balloons.iter().filter(|b| b.panel == p.id).for_each(print_balloon);
    }
    let mut rest = v.balloons.iter().filter(|b| v.panels.iter().all(|p| p.id != b.panel)).peekable();
    if rest.peek().is_some() {
        println!("ページ全体");
        rest.for_each(print_balloon);
    }
    print_diagnostics(v.page, &v.diagnostics);
}

fn apply(at: At, target: Target, edits: &Path, as_json: bool, dry_run: bool) -> anyhow::Result<bool> {
    let body = read_input(edits)?;
    let (root, project) = (at.root, || at.project());
    let (result, path) = match target {
        Target::Book => (request(&body).and_then(|r| apply_book_request(root, &r, dry_run)), root.join(BOOK_FILE)),
        Target::Page(n) => {
            let project = project()?;
            (request(&body).and_then(|r| apply_request(&project, n, &r, dry_run)), project.page_path(n))
        }
        Target::Pages => unreachable!("呼ぶ前に断っている"),
    };
    let view = |source: &str| match target {
        Target::Book => Some(work::book_view(root, source)),
        Target::Page(n) => project().ok().and_then(|p| work::page_view(&p, n, source)),
        Target::Pages => None,
    };
    match result {
        Ok(source) if as_json => println!("{}", serde_json::to_string_pretty(&view(&source))?),
        Ok(source) => {
            let done = if dry_run {
                "編集できます（まだ書き換えていません）"
            } else {
                "書き換えました"
            };
            println!("{} を{done}。版は {} です", path.display(), version(&source));
            if let Target::Page(n) = target {
                print_diagnostics(n, &show(&project()?, n, &source)?.diagnostics);
            }
        }
        Err(e) if as_json => {
            println!("{}", serde_json::to_string_pretty(&work::refusal(&e, view))?);
            return Ok(false);
        }
        Err(e) => return Err(e.into()),
    }
    Ok(true)
}

fn travel(root: &Path, target: Target, step: Step) -> anyhow::Result<bool> {
    let done = history::travel(root, target, None, step)?;
    let what = match step {
        Step::Undo => "を元に戻しました",
        Step::Redo => "をやり直しました",
        Step::To(_) => "を指定の版にしました",
    };
    println!("{target}{what}。版は {} です", done.version);
    done.notes.iter().for_each(|n| println!("  {n}"));
    let page = target.name();
    match step {
        Step::Undo => println!("やり直すには: komagumi redo {page}"),
        Step::Redo => println!("元に戻すには: komagumi undo {page}"),
        Step::To(_) => println!("前の状態にするには: komagumi undo {page} --to {}", done.from),
    }
    match target {
        Target::Page(n) => print_diagnostics(n, &show(&Project::open(root)?, n, &done.source)?.diagnostics),
        Target::Pages => println!("{STALE_IMAGES}"),
        Target::Book => {}
    }
    Ok(true)
}

fn show_history(root: &Path, target: Option<Target>, as_json: bool) -> anyhow::Result<bool> {
    Project::open(root)?;
    let entries = history::list(root, target);
    if as_json {
        println!("{}", serde_json::to_string_pretty(&entries)?);
    } else if entries.is_empty() {
        println!("履歴はまだありません。komagumi で編集または書き出しを行うと記録されます");
    } else {
        for e in entries {
            let name = e.target.parse::<Target>().map_or(e.target.clone(), |t| t.to_string());
            let mark = if e.current { "*" } else { " " };
            let undone = if e.undone { "（取り消し済み）" } else { "" };
            println!("{mark} {} {name} {}{undone}  {}", e.version, e.note, e.ago);
        }
        println!("* が現在の状態です。戻すには: komagumi undo <ページ番号 | book | pages> --to <版>");
    }
    Ok(true)
}

fn record_fonts(root: &Path) -> anyhow::Result<bool> {
    let (project, _) = work::open(At { root, edition: None }, vec![])?;
    let changed = record(&project)?;
    let path = root.join(lock::LOCK_FILE);
    println!("{} {}", path.display(), if changed { "を更新しました" } else { "に変更はありません" });
    Ok(true)
}

/// `ja` か `en`
fn language(code: &str) -> Language {
    Language::ALL.into_iter().find(|l| l.code() == code).unwrap_or_default()
}

fn new(dir: &Path, language: &str) -> anyhow::Result<()> {
    starter::create(dir, None, self::language(language))?;
    println!("{} に作品を作成しました", dir.display());
    // 空白のある名前でも、そのまま貼って動くようにする
    let dir = dir.display().to_string();
    let dir = if dir.contains(char::is_whitespace) { format!("\"{dir}\"") } else { dir };
    println!("次は: komagumi -p {dir} render");
    Ok(())
}
