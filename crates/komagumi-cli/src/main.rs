mod arts;
mod layouts;
mod mcp;
mod work;

use komagumi_core::{tr, trf};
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
use komagumi_core::{Diagnostic, Project, lines, locale, lock, schema, starter};
use komagumi_render::export::{Export, Recipient};
use komagumi_render::tone::Tone;
use komagumi_render::{Format, save};
use serde::de::DeserializeOwned;

use komagumi_render::export::record_fonts as record;
use work::{At, Drawing, Kind, UsedFonts};

#[derive(Parser)]
#[command(name = "komagumi", version)]
#[command(about = tr!(
    "AIと人が同じ原稿を扱えるマンガ組版ツール",
    "Manga typesetting tool where humans and AI share the same manuscript"
))]
struct Cli {
    #[arg(help = tr!("作品フォルダ", "Project folder"))]
    #[arg(short, long, global = true, default_value = ".")]
    project: PathBuf,
    #[arg(help = tr!(
        "英語版（en）を対象に操作する（省略時は元の言語版）",
        "Target the English edition (en) (defaults to the original edition)"
    ))]
    #[arg(long, global = true, value_parser = ["ja", "en"])]
    edition: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = tr!("新しい作品フォルダを作成する", "Create a new project folder"))]
    New {
        #[arg(help = tr!("作成先のフォルダ", "Folder to create"))]
        dir: PathBuf,
        #[arg(help = tr!(
            "作品の言語（ja: 日本語、en: 英語／横書き・左開き・アメコミ判）",
            "Project language (ja: Japanese; en: English, horizontal text, left-to-right, US comic size)"
        ))]
        #[arg(long, default_value = locale::language().code(), value_parser = ["ja", "en"])]
        language: String,
    },
    #[command(about = tr!(
        "ページを画像（PNG / JPEG / WebP / レイヤー分けPSD）として書き出す",
        "Render pages to images (PNG, JPEG, WebP, or layered PSD)"
    ))]
    Render(RenderArgs),
    #[command(about = tr!(
        "全ページを見開き形式で1枚の画像に並べて書き出す（構成確認用）",
        "Render all pages as spreads in a single image (for checking flow)"
    ))]
    Overview {
        #[arg(help = tr!("対象のページ番号（省略時は全ページ）", "Page numbers (all pages if omitted)"))]
        pages: Vec<u32>,
        #[arg(help = tr!("出力先のファイルパス（省略時は out/overview.png）", "Output file path (default: out/overview.png)"))]
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(help = tr!("出力解像度（dpi）", "Output resolution (dpi)"))]
        #[arg(long, default_value_t = 60.0, value_parser = dpi)]
        dpi: f32,
        #[arg(help = tr!(
            "1ページ目の配置側（右開きでは right で1-2、left で2-3が見開き。省略時は作品設定）",
            "Which side page 1 starts on (for right-to-left reading, right pairs pages 1-2 and left pairs 2-3; defaults to project settings)"
        ))]
        #[arg(long, value_enum)]
        first_side: Option<FirstSide>,
        #[arg(help = art_guide())]
        #[arg(long)]
        art: bool,
    },
    #[command(about = tr!(
        "必要な絵の一覧を出す（描く内容、縦横比、画素数、フキダシの重なる所）",
        "List the artwork each panel needs (description, aspect ratio, pixel size, balloon areas)"
    ))]
    Art {
        #[arg(help = tr!("対象のページ番号（省略時は全ページ）", "Page numbers (all pages if omitted)"))]
        pages: Vec<u32>,
        #[arg(help = tr!("一覧を保存するファイル（省略時は画面に表示）", "File to save the list to (printed if omitted)"))]
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(help = tr!("JSON形式で出力する（省略時はMarkdown）", "Output as JSON (default: Markdown)"))]
        #[arg(long)]
        json: bool,
    },
    #[command(about = tr!(
        "1冊のPDF、電子書籍（EPUB）、または印刷所入稿用データを書き出す",
        "Export a single PDF, an e-book (EPUB), or print-ready files"
    ))]
    Export(ExportArgs),
    #[command(about = tr!(
        "原稿を自動検査する（エラーがあると終了コード 1 を返す）",
        "Check the manuscript for issues (exits with code 1 on errors)"
    ))]
    Check {
        #[arg(help = tr!("対象のページ番号（省略時は全ページ）", "Page numbers (all pages if omitted)"))]
        pages: Vec<u32>,
        #[arg(help = tr!(
            "印刷・製本向けのチェックも行う（のど側の断ち切り、余白へのセリフはみ出し、ページ数、モノクロ解像度、絵の入れ忘れ）",
            "Include print and binding checks (spine-side bleed, text in margins, page count, black-and-white resolution, panels still awaiting art)"
        ))]
        #[arg(long)]
        print: bool,
        #[arg(help = tr!("結果をJSON形式で出力する", "Output results as JSON"))]
        #[arg(long)]
        json: bool,
    },
    #[command(about = tr!("新しいページを追加する（既存ページは上書きしない）", "Add a new page (never overwrites existing pages)"))]
    Add {
        #[arg(help = tr!("追加するページ番号（省略時は末尾に追加）", "Page number to add (appends at the end if omitted)"))]
        page: Option<u32>,
        #[arg(help = tr!(
            "読み込む原稿ファイル（TOML）。`-` で標準入力から読み込む（省略時はテンプレート）",
            "TOML manuscript file to import (use `-` for stdin; defaults to a template)"
        ))]
        #[arg(long)]
        from: Option<PathBuf>,
    },
    #[command(about = tr!("ページを指定位置に移動し、間のページ番号を振り直す", "Move a page and renumber the pages in between"))]
    Move {
        #[arg(help = tr!("移動元のページ番号", "Page number to move"))]
        page: u32,
        #[arg(help = tr!("移動先のページ番号", "Target page number"))]
        to: u32,
    },
    #[command(about = tr!(
        "ページを削除し、後続のページ番号を詰める（komagumi undo pages で復元可能）",
        "Remove pages and renumber following pages (undo with komagumi undo pages)"
    ))]
    Remove {
        #[arg(help = tr!("削除するページ番号", "Page numbers to remove"))]
        #[arg(required = true)]
        pages: Vec<u32>,
    },
    #[command(about = tr!(
        "ページに編集ロックをかける（完成済みページの誤編集・削除を防止）",
        "Lock pages to prevent accidental edits or deletion"
    ))]
    Protect {
        #[arg(help = tr!("対象のページ番号", "Page numbers"))]
        #[arg(required = true)]
        pages: Vec<u32>,
        #[arg(help = tr!("ロックを解除する", "Unlock pages"))]
        #[arg(long)]
        off: bool,
    },
    #[command(about = tr!("ページの構成と計算後のレイアウト座標を表示する", "Show page structure and computed layout coordinates"))]
    Show {
        #[arg(help = tr!("ページ番号（`book` で komagumi.toml を表示）", "Page number (`book` shows komagumi.toml)"))]
        page: Target,
        #[arg(help = tr!("JSON形式で出力する", "Output as JSON"))]
        #[arg(long)]
        json: bool,
    },
    #[command(about = tr!("全ページのセリフを読む順に一覧表示する", "List dialogue across pages in reading order"))]
    Lines {
        #[arg(help = tr!("対象のページ番号（省略時は全ページ）", "Page numbers (all pages if omitted)"))]
        pages: Vec<u32>,
        #[arg(help = tr!(
            "指定した文字列を含むセリフのみ表示する（ルビと改行を無視して検索）",
            "Show only lines containing this text (ignores ruby and line breaks)"
        ))]
        #[arg(long, value_name = tr!("文字列", "TEXT"))]
        find: Option<String>,
        #[arg(help = tr!("JSON形式で出力する", "Output as JSON"))]
        #[arg(long)]
        json: bool,
    },
    #[command(about = tr!(
        "全ページのセリフ内の語句を一括置換する（ルビ付きの語句はルビごと置換）",
        "Replace text in dialogue across pages (replaces words together with their ruby)"
    ))]
    Replace {
        #[arg(help = tr!("検索する文字列", "Text to find"))]
        from: String,
        #[arg(help = tr!("置換後の文字列（\"\" で削除）", "Replacement text (use \"\" to delete)"))]
        to: String,
        #[arg(help = tr!("対象のページ番号（省略時は全ページ）", "Page numbers (all pages if omitted)"))]
        pages: Vec<u32>,
        #[arg(help = tr!("変更内容を確認するだけで原稿は書き換えない", "Preview changes without modifying the manuscript"))]
        #[arg(long)]
        dry_run: bool,
    },
    #[command(about = tr!(
        "編集コマンド（JSON）を一括適用する（1件でも失敗すると全体をロールバック）",
        "Apply a batch of JSON edit commands (rolls back all changes if any command fails)"
    ))]
    Apply {
        #[arg(help = tr!("ページ番号（`book` で komagumi.toml を対象）", "Page number (`book` edits komagumi.toml)"))]
        page: Target,
        #[arg(help = tr!(
            "編集コマンドのJSONファイル（`-` で標準入力から読み込む）",
            "JSON file of edit commands (use `-` for stdin)"
        ))]
        edits: PathBuf,
        #[arg(help = tr!("結果をJSON形式で出力する", "Output results as JSON"))]
        #[arg(long)]
        json: bool,
        #[arg(help = tr!("検証のみで原稿は書き換えない", "Validate edits without modifying the manuscript"))]
        #[arg(long)]
        dry_run: bool,
    },
    #[command(about = tr!("直前の編集を1つ元に戻す", "Undo the last edit"))]
    Undo {
        #[arg(help = tr!(
            "対象（ページ番号、`book`、`pages`）。省略時は最後に編集した対象",
            "Target to undo: a page number, `book`, or `pages` (defaults to the last edited target)"
        ))]
        page: Option<Target>,
        #[arg(help = tr!(
            "指定した版へ戻す（版は komagumi history で確認）",
            "Restore a specific version (list versions with komagumi history)"
        ))]
        #[arg(long, value_name = tr!("版", "VERSION"), requires = "page")]
        to: Option<String>,
    },
    #[command(about = tr!("元に戻した編集を1つやり直す", "Redo the last undone edit"))]
    Redo {
        #[arg(help = tr!(
            "対象（ページ番号、`book`、`pages`）。省略時は最後に元に戻した対象",
            "Target to redo: a page number, `book`, or `pages` (defaults to the last undone target)"
        ))]
        page: Option<Target>,
    },
    #[command(about = tr!("編集履歴を新しい順に表示する", "Show edit history, newest first"))]
    History {
        #[arg(help = tr!(
            "対象（ページ番号、`book`、`pages`）。省略時は作品全体",
            "Target to show: a page number, `book`, or `pages` (defaults to the whole project)"
        ))]
        page: Option<Target>,
        #[arg(help = tr!("JSON形式で出力する", "Output as JSON"))]
        #[arg(long)]
        json: bool,
    },
    #[command(about = tr!("現在使用しているフォントを fonts.lock に記録し直す", "Update fonts.lock with the fonts currently in use"))]
    Lock,
    #[command(about = tr!("原稿フォーマットの解説を表示する", "Show the manuscript format guide"))]
    Format,
    #[command(about = tr!(
        "原稿フォーマットのJSON Schemaを出力する（エディタ補完・バリデーション用）",
        "Output the manuscript JSON Schema (for editor completion and validation)"
    ))]
    Schema {
        #[arg(help = tr!(
            "page は pages/ のページ原稿、book は komagumi.toml",
            "Schema target: `page` for pages/ manuscripts, `book` for komagumi.toml"
        ))]
        #[arg(value_enum, default_value = "page")]
        kind: SchemaKind,
    },
    #[command(about = tr!(
        "AIクライアント向けのMCPサーバーを標準入出力で起動する（操作対象は -p の作品フォルダ内のみ）",
        "Start the stdio MCP server for AI clients (scoped to the -p project folder)"
    ))]
    Mcp,
}

#[derive(Args)]
struct ExportArgs {
    #[arg(help = tr!("対象のページ番号（省略時は全ページ）", "Page numbers (all pages if omitted)"))]
    pages: Vec<u32>,
    #[arg(help = tr!(
        "提出先プリセット（形式・解像度・塗り足し・隠しノンブルを一括設定。out/print-mono 等に出力）",
        "Recipient preset (sets format, resolution, bleed area, and hidden page numbers; outputs to out/print-mono, etc.)"
    ))]
    #[arg(long = "for", value_enum, value_name = tr!("提出先", "RECIPIENT"),
        conflicts_with_all = ["format", "bleed", "marks", "hidden_numbers", "color", "dpi", "lossless", "height"])]
    recipient: Option<To>,
    #[arg(help = tr!(
        "出力形式（省略時は -o の拡張子から自動判定、既定は pdf）",
        "Output format (inferred from -o extension if omitted; default: pdf)"
    ))]
    #[arg(short, long, value_enum)]
    format: Option<BookFormat>,
    #[arg(help = tr!(
        "出力ファイルパス（pdf / epub のみ。省略時は out/book.pdf または out/book.epub）",
        "Output file path (pdf and epub only; default: out/book.pdf or out/book.epub)"
    ))]
    #[arg(short, long)]
    output: Option<PathBuf>,
    #[arg(help = tr!("塗り足しを含めて書き出す（印刷用）", "Include bleed area (for printing)"))]
    #[arg(long)]
    bleed: bool,
    #[arg(help = tr!("トンボを付ける（印刷用・塗り足しも自動的に含まれる）", "Add crop marks (for printing; automatically includes bleed area)"))]
    #[arg(long)]
    marks: bool,
    #[arg(help = tr!(
        "ページ番号が非表示のページに隠しノンブルを入れる（印刷用。ファイル名もノンブル基準になり out/print に出力）",
        "Add hidden page numbers on unnumbered pages (for printing; names files by page number in out/print)"
    ))]
    #[arg(long)]
    hidden_numbers: bool,
    #[arg(help = tr!(
        "カラーモード（gray: グレースケール、bw: モノクロ2値・網点化。bw は600dpi以上を推奨）",
        "Color mode (gray: grayscale; bw: 1-bit black and white with halftone, 600+ dpi recommended)"
    ))]
    #[arg(long, value_enum)]
    color: Option<Ink>,
    #[arg(help = tr!(
        "画像の解像度（dpi。省略時は 150、psd / psd-flat は 350）",
        "Image resolution in dpi (default: 150, or 350 for psd and psd-flat)"
    ))]
    #[arg(long, value_parser = dpi)]
    dpi: Option<f32>,
    #[arg(help = tr!(
        "画像を無劣化で埋め込む（省略時は高画質JPEGで圧縮）",
        "Embed lossless images (defaults to high-quality JPEG compression)"
    ))]
    #[arg(long)]
    lossless: bool,
    #[arg(help = tr!("電子書籍のページ画像の高さ（px。省略時は 2560）", "E-book page image height in px (default: 2560)"))]
    #[arg(long, value_name = "PX")]
    height: Option<u32>,
    #[arg(help = tr!(
        "ネームを書き出す（絵がまだないコマに描く内容を重ねた確認用PDF。out/storyboard.pdf に出力）",
        "Export a storyboard: a review PDF with art descriptions in panels that have no image yet (out/storyboard.pdf)"
    ))]
    #[arg(long, conflicts_with_all = ["recipient", "format", "bleed", "marks", "hidden_numbers", "color", "dpi", "lossless", "height"])]
    storyboard: bool,
}

fn art_guide() -> &'static str {
    tr!(
        "絵がまだないコマに、コマのIDと描く内容（art）を重ねて表示する（確認用）",
        "Overlay the panel ID and art description (art) on panels that have no image yet"
    )
}

#[derive(Args)]
struct RenderArgs {
    #[arg(help = tr!("対象のページ番号（省略時は全ページ）", "Page numbers (all pages if omitted)"))]
    pages: Vec<u32>,
    #[arg(help = tr!(
        "出力ファイルパス（1ページ指定時のみ。省略時は out/001.png 等）",
        "Output file path (single page only; default: out/001.png, etc.)"
    ))]
    #[arg(short, long)]
    output: Option<PathBuf>,
    #[arg(help = tr!(
        "画像形式（省略時は --output の拡張子または PNG。webp は可逆圧縮、psd はレイヤー分け）",
        "Image format (inferred from --output or defaults to PNG; webp is lossless, psd is layered)"
    ))]
    #[arg(long, value_enum)]
    format: Option<ImageFormat>,
    #[arg(help = tr!(
        "解像度（dpi。確認用は 150、印刷用は 350〜600 が目安。省略時は 150、psd は 350）",
        "Resolution in dpi (150 for preview, 350-600 for print; default: 150, or 350 for psd)"
    ))]
    #[arg(long, value_parser = dpi)]
    dpi: Option<f32>,
    #[arg(help = tr!("塗り足しを含めて書き出す（印刷用）", "Include bleed area (for printing)"))]
    #[arg(long, conflicts_with = "panel")]
    bleed: bool,
    #[arg(help = tr!(
        "指定したIDのコマのみ拡大描画する（1ページ指定時のみ）",
        "Render only the specified panel ID, zoomed in (single page only)"
    ))]
    #[arg(long, value_name = "ID")]
    panel: Option<String>,
    #[arg(help = tr!(
        "コマ・フキダシのIDと保護領域（keepout）を重ねて表示する（確認用）",
        "Overlay panel/balloon IDs and protected areas (keepout)"
    ))]
    #[arg(long)]
    ids: bool,
    #[arg(help = tr!(
        "コマごとに at の座標グリッド（0.1刻み）を重ねて表示する（確認用）",
        "Overlay a 0.1-step coordinate grid for at on each panel"
    ))]
    #[arg(long)]
    grid: bool,
    #[arg(help = tr!(
        "印刷・製本時の安全領域（仕上がりから5mm、のど側10mm内側）を重ねて表示する（確認用）",
        "Overlay the print safe area (5 mm inside trim, 10 mm on the spine side)"
    ))]
    #[arg(long)]
    safe: bool,
    #[arg(help = art_guide())]
    #[arg(long)]
    art: bool,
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
    #[value(help = tr!("固定レイアウトの電子書籍", "Fixed-layout e-book"))]
    Epub,
    #[value(help = tr!("1ページずつの画像", "One image per page"))]
    Png,
    #[value(alias = "jpg")]
    Jpeg,
    Webp,
    #[value(help = tr!("レイヤー分け", "Layered PSD"))]
    Psd,
    #[value(help = tr!("レイヤーを1枚にまとめたPSD。印刷所に出すときに使う", "Flattened single-layer PSD for printing"))]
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
    #[value(help = tr!("印刷所入稿（モノクロ本文：600dpi グレースケールPSD）", "Print submission, monochrome pages (600 dpi grayscale PSD)"))]
    PrintMono,
    #[value(help = tr!("印刷所入稿（カラー本文：350dpi PSD）", "Print submission, color pages (350 dpi PSD)"))]
    PrintColor,
    #[value(help = tr!("Amazon KDP ペーパーバック（1冊のPDF）", "Amazon KDP paperback (single PDF)"))]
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
        _ => Err(tr!("10〜2400の数で指定してください", "Must be a number between 10 and 2400").into()),
    }
}

fn main() -> anyhow::Result<ExitCode> {
    locale::start();
    let cli = Cli::parse();
    let root = &cli.project;
    let at = At { root, edition: cli.edition.as_deref().map(language) };
    let ok = match cli.command {
        Command::New { dir, language } => new(&dir, &language).map(|()| true),
        Command::Render(args) => render_pages(at, args),
        Command::Overview { pages, output, dpi, first_side, art } => {
            overview(at, pages, output, dpi, first_side, Guides { art, ..Guides::default() })
        }
        Command::Art { pages, output, json } => list_arts(at, pages, output, json),
        Command::Export(args) => export(at, args),
        Command::Check { pages, print, json } => check(at, pages, print, json),
        Command::Add { page, from } => add(root, page, from.as_deref()),
        Command::Move { page, to } => Ok(rearranged(
            &move_page(&Project::open(root)?, page, to, None)?,
            &trf!("{page}ページを移動しました", "Moved page {page}"),
        )),
        Command::Remove { pages } => {
            let done = remove_pages(&Project::open(root)?, &pages, None)?;
            Ok(rearranged(&done, tr!("ページを削除しました", "Removed pages")))
        }
        Command::Protect { pages, off } => protect(root, &pages, !off),
        Command::Show { page: Target::Book, json } => show_book(root, json),
        Command::Show { page: Target::Pages, .. } | Command::Apply { page: Target::Pages, .. } => {
            bail!(tr!(
                "ページ番号または book を指定してください。ページ構成を変更するには komagumi move / remove を使用します",
                "Specify a page number or book. Use komagumi move or komagumi remove to reorder or delete pages"
            ))
        }
        Command::Show { page: Target::Page(n), json } => show_page(at, n, json),
        Command::Lines { pages, find, json } => show_lines(at, pages, find.as_deref(), json),
        Command::Replace { from, to, pages, dry_run } => replace_lines(at, &from, &to, pages, dry_run),
        Command::Apply { page, edits, json, dry_run } => apply(at, page, &edits, json, dry_run),
        Command::Undo { page, to } => {
            let target = page
                .or_else(|| history::last_edited(root))
                .context(tr!("元に戻せる編集がありません", "Nothing to undo"))?;
            travel(root, target, to.as_deref().map_or(Step::Undo, Step::To))
        }
        Command::Redo { page } => {
            let target = page
                .or_else(|| history::last_undone(root))
                .context(tr!("やり直せる編集がありません", "Nothing to redo"))?;
            travel(root, target, Step::Redo)
        }
        Command::History { page, json } => show_history(root, page, json),
        Command::Lock => record_fonts(root),
        Command::Format => {
            print!("{}", komagumi_core::format_guide());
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
            Severity::Error => tr!("エラー", "error"),
            Severity::Warning => tr!("警告", "warning"),
        };
        eprintln!("{}", trf!("{label}: {page}ページ {d}", "{label}: page {page}, {d}"));
    }
}

fn render_pages(at: At, args: RenderArgs) -> anyhow::Result<bool> {
    let root = at.root;
    let RenderArgs { pages, output, format, dpi, bleed, panel, ids, grid, safe, art } = args;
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
        bail!(tr!(
            "--output と --panel は1ページだけ書き出すときに使えます",
            "--output and --panel can only be used when rendering a single page"
        ));
    }
    let mut ok = true;
    let mut fonts = UsedFonts::default();
    let how = Drawing { dpi, bleed, panel, guides: Guides { ids, grid, safe, art } };
    for n in pages {
        let (scene, options) = how.plan(&project, &project.page(n)?, &mut fonts)?;
        let path = output.clone().unwrap_or_else(|| {
            // 確認用の表示で、仕上がりの画像を上書きしない
            let panel = how.panel.as_ref().map(|p| format!("-{p}")).unwrap_or_default();
            let guides = [(ids, "-ids"), (grid, "-grid"), (safe, "-safe"), (art, "-art")];
            let guides = guides.map(|(on, name)| if on { name } else { "" }).concat();
            project.out().join(format!("{n:03}{panel}{guides}.{}", format.extension()))
        });
        work::create_parent(&path)?;
        let [width, height] = save(&scene, options, &path, format)?;
        println!("{}", trf!("{}（{width}×{height}px）", "{} ({width} x {height} px)", path.display()));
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
    guides: Guides,
) -> anyhow::Result<bool> {
    let first_side = first_side.map(|side| match side {
        FirstSide::Left => Side::Left,
        FirstSide::Right => Side::Right,
    });
    let result = work::overview(at, pages, first_side, guides, |_| dpi)?;
    let path = match output {
        Some(path) => path,
        None => at.project()?.out().join(if guides.art { "overview-art.png" } else { "overview.png" }),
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
    println!(
        "{}",
        trf!(
            "{}（{}ページ、{}×{}px）",
            "{} (pages: {}, {} x {} px)",
            path.display(),
            result.pages.len(),
            result.image.width,
            result.image.height
        )
    );
    Ok(ok)
}

/// 必要な絵の一覧を、画面かファイルに出す
fn list_arts(at: At, pages: Vec<u32>, output: Option<PathBuf>, as_json: bool) -> anyhow::Result<bool> {
    let (title, found) = work::arts(at, pages)?;
    let text = if as_json { serde_json::to_string_pretty(&found)? + "\n" } else { arts::markdown(&title, &found) };
    match output {
        Some(path) => {
            work::create_parent(&path)?;
            std::fs::write(&path, text)
                .with_context(|| trf!("{} に書き込めません", "Cannot write to {}", path.display()))?;
            println!("{}", trf!("{}（{}枚）", "{} (pictures: {})", path.display(), found.arts.len()));
        }
        None => print!("{text}"),
    }
    Ok(found.problems.is_empty())
}

fn export(at: At, args: ExportArgs) -> anyhow::Result<bool> {
    let ExportArgs {
        pages,
        recipient,
        format,
        output,
        bleed,
        marks,
        hidden_numbers,
        color,
        dpi,
        lossless,
        height,
        storyboard,
    } = args;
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
                bail!(tr!(
                    "--dpi は画像形式（png 等）でのみ指定できます。電子書籍の解像度は --height で指定してください",
                    "--dpi is only supported for image formats (such as png). For e-books, use --height instead"
                ))
            }
            None => work::book_kind(format == BookFormat::Epub, lossless, height)?,
        };
        work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
    };
    if output.is_some() && matches!(how.kind, Kind::Pages { .. }) {
        bail!(tr!(
            "--output は1冊にまとめる形式（pdf / epub）でのみ指定できます",
            "--output is only supported for single-file formats (pdf or epub)"
        ));
    }
    how.file = output;
    how.storyboard = storyboard;
    let result = work::export(at, pages, how)?;
    for p in &result.pages {
        print_diagnostics(p.page, &p.diagnostics);
    }
    result.notes.iter().for_each(|n| eprintln!("{n}"));
    match &result.files[..] {
        [file] => println!("{}", trf!("{}（{}ページ）", "{} (pages: {})", file.display(), result.pages.len())),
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
        println!(
            "{}",
            trf!(
                "{}ページを検査しました（エラー{}件、警告{}件）",
                "Checked pages: {} (errors: {}, warnings: {})",
                report.pages.len(),
                report.errors,
                report.warnings
            )
        );
    }
    Ok(report.errors == 0)
}

fn protect(root: &Path, pages: &[u32], on: bool) -> anyhow::Result<bool> {
    let project = Project::open(root)?;
    for page in pages {
        match (set_locked(&project, *page, on)?, on) {
            (true, true) => {
                println!(
                    "{}",
                    trf!(
                        "{page}ページに編集ロックをかけました。解除するには: komagumi protect {page} --off",
                        "Locked page {page}. To unlock: komagumi protect {page} --off"
                    )
                );
            }
            (true, false) => println!("{}", trf!("{page}ページの編集ロックを解除しました", "Unlocked page {page}")),
            (false, true) => {
                println!("{}", trf!("{page}ページは既にロックされています", "Page {page} is already locked"))
            }
            (false, false) => println!("{}", trf!("{page}ページはロックされていません", "Page {page} is not locked")),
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
        println!("{}", trf!("# 版 {}\n{source}", "# Version {}\n{source}", version(&source)));
    }
    Ok(view["error"].is_null())
}

/// 改行を「／」にして、1行にする
fn one_line(text: &str) -> String {
    text.trim().replace('\n', tr!("／", " / "))
}

fn show_lines(at: At, pages: Vec<u32>, find: Option<&str>, as_json: bool) -> anyhow::Result<bool> {
    let (project, pages) = work::open(at, pages)?;
    let found = lines::lines(&project, &pages, find)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&found)?);
        return Ok(true);
    }
    for page in found.iter().filter(|p| !p.lines.is_empty()) {
        println!("{}", trf!("{}ページ", "Page {}", page.page));
        for l in &page.lines {
            println!(
                "  {} {}",
                l.target,
                if l.text.is_empty() { tr!("（未翻訳）", "(untranslated)").into() } else { one_line(&l.text) }
            );
            l.original.iter().for_each(|o| println!("{}", trf!("    原文: {}", "    original: {}", one_line(o))));
        }
    }
    let count: usize = found.iter().map(|p| p.lines.len()).sum();
    println!(
        "{}",
        trf!(
            "セリフ{count}個（{}ページ）",
            "Lines: {count} (pages: {})",
            found.iter().filter(|p| !p.lines.is_empty()).count()
        )
    );
    Ok(true)
}

fn replace_lines(at: At, from: &str, to: &str, pages: Vec<u32>, dry_run: bool) -> anyhow::Result<bool> {
    let (project, pages) = work::open(at, pages)?;
    let done = lines::replace(&project, &pages, from, to, dry_run)?;
    for (page, c) in done.pages.iter().flat_map(|r| r.changes.iter().map(move |c| (r.page, c))) {
        println!(
            "{}",
            trf!(
                "{page}ページ {}\n  {}\n  → {}",
                "Page {page}, {}\n  {}\n  -> {}",
                c.target,
                one_line(&c.before),
                one_line(&c.after)
            )
        );
    }
    if !done.locked.is_empty() {
        let pages = done.locked.iter().map(u32::to_string).collect::<Vec<_>>().join(tr!("、", ", "));
        println!(
            "{}",
            trf!(
                "{pages}ページにも該当箇所がありますが、編集ロック中のためスキップしました",
                "Skipped locked pages with matches: {pages}"
            )
        );
    }
    let count: usize = done.pages.iter().flat_map(|r| &r.changes).map(|c| c.count).sum();
    match (count, dry_run) {
        (0, _) if !done.locked.is_empty() => {}
        (0, _) => println!("{}", trf!("「{from}」は見つかりませんでした", "\"{from}\" not found")),
        (_, true) => println!(
            "{}",
            trf!(
                "{count}か所を置換予定です（dry-runのため原稿は変更していません）",
                "Matches to replace: {count} (dry run; manuscript unchanged)"
            )
        ),
        (_, false) => {
            println!("{}", trf!("{count}か所を置換しました", "Replaced: {count}"));
            let pages = done.pages.iter().map(|r| format!("komagumi undo {}", r.page)).collect::<Vec<_>>();
            println!(
                "{}",
                trf!(
                    "元に戻すにはページごとに実行してください: {}",
                    "To undo, run for each page: {}",
                    pages.join(tr!("、", ", "))
                )
            );
        }
    }
    Ok(true)
}

fn add(root: &Path, page: Option<u32>, from: Option<&Path>) -> anyhow::Result<bool> {
    let source = from.map(read_input).transpose()?;
    let (project, page) = work::add_page(root, page, source.as_deref())?;
    println!("{}", trf!("{} を作成しました", "Created {}", project.page_path(page).display()));
    Ok(true)
}

fn rearranged(done: &Rearranged, what: &str) -> bool {
    println!("{}", trf!("{what}（全{}ページ）", "{what} (total pages: {})", done.pages.len()));
    done.renumbered
        .iter()
        .for_each(|[from, to]| println!("{}", trf!("  {from}ページ → {to}ページ", "  page {from} -> page {to}")));
    println!("{}", stale_images());
    println!("{}", tr!("元に戻すには: komagumi undo pages", "To undo: komagumi undo pages"));
    true
}

/// 並びを変えたあとの案内
fn stale_images() -> &'static str {
    tr!(
        "out/ の画像やPDFは変更前の構成のままです。必要に応じて書き出し直してください",
        "Existing files in out/ still reflect the previous page order. Re-export if needed"
    )
}

/// ファイルか、`-` なら標準入力を読む
fn read_input(path: &Path) -> anyhow::Result<String> {
    if path == Path::new("-") {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).context(tr!("標準入力を読めません", "Cannot read standard input"))?;
        return Ok(s);
    }
    std::fs::read_to_string(path).with_context(|| trf!("{} を読めません", "Cannot read {}", path.display()))
}

fn request<E: DeserializeOwned>(body: &str) -> Result<Request<E>, ApplyError> {
    serde_json::from_str(body).map_err(|e| {
        ApplyError::Failed(komagumi_core::Error::Edit(trf!(
            "編集コマンドのJSONを読み込めません: {e}。{{ \"version\": \"…\", \"edits\": [ … ] }} の形式で指定してください",
            "Cannot parse edit commands JSON: {e}. Expected format: {{ \"version\": \"...\", \"edits\": [ ... ] }}"
        )))
    })
}

fn print_balloon(b: &BalloonView) {
    println!(
        "{}",
        trf!(
            "  {} {} 中心[{:.1}, {:.1}] 大きさ{:.1}×{:.1} {}級 「{}」",
            "  {} {} center [{:.1}, {:.1}] size {:.1} x {:.1} {} Q \"{}\"",
            b.id,
            b.shape,
            b.center[0],
            b.center[1],
            b.size[0],
            b.size[1],
            b.font_size,
            b.lines.join(tr!("／", " / "))
        )
    );
}

fn print_view(v: &PageView) {
    let facing = v.facing.map(|n| trf!("、向かいは{n}ページ", ", facing page {n}")).unwrap_or_default();
    let locked = if v.locked { tr!("、編集ロック中", ", locked") } else { "" };
    let edition = if v.edition.is_some() { tr!("の英語版", " (English edition)") } else { "" };
    println!(
        "{}",
        trf!(
            "{}ページ{edition} {}×{}mm{facing}{locked}（版 {}）",
            "Page {}{edition}, {} x {} mm{facing}{locked} (version {})",
            v.page,
            v.size[0],
            v.size[1],
            v.version
        )
    );
    for p in &v.panels {
        let [l, t, r, b] = p.frame;
        print!(
            "{}",
            trf!("コマ {} [{l:.1}, {t:.1}]〜[{r:.1}, {b:.1}]", "Panel {} [{l:.1}, {t:.1}] to [{r:.1}, {b:.1}]", p.id)
        );
        match (&p.image, &p.joined) {
            (_, Some(j)) if j.continues => println!(
                "{}",
                trf!(
                    " {}ページのコマ {} からの見開き連結",
                    " continues across the spread from panel {1} on page {0}",
                    j.page,
                    j.panel
                )
            ),
            (Some(i), joined) => {
                let to = joined.as_ref().map(|j| {
                    trf!("、{}ページのコマ {} に連結", ", continues to panel {1} on page {0}", j.page, j.panel)
                });
                println!("{}", trf!(" {}（約{}dpi{}）", " {} (~{} dpi{})", i.path, i.dpi, to.unwrap_or_default()));
            }
            (None, _) => println!(
                "{}",
                match &p.art {
                    Some(art) => trf!(" 絵待ち「{}」", " awaiting art \"{}\"", one_line(art)),
                    None => tr!(" 画像なし", " no image").into(),
                }
            ),
        }
        if let Some(c) = &p.cutout {
            let [x, y] = c.at;
            println!(
                "{}",
                trf!(
                    "  飛び出し画像 {} 中心[{x:.2}, {y:.2}] 高さ{:.2}（約{}dpi）",
                    "  Breakout image {} center [{x:.2}, {y:.2}] height {:.2} (~{} dpi)",
                    c.path,
                    c.height,
                    c.dpi
                )
            );
        }
        v.balloons.iter().filter(|b| b.panel == p.id).for_each(print_balloon);
    }
    let mut rest = v.balloons.iter().filter(|b| v.panels.iter().all(|p| p.id != b.panel)).peekable();
    if rest.peek().is_some() {
        println!("{}", tr!("ページ全体", "Whole page"));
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
        Target::Pages => unreachable!(),
    };
    let view = |source: &str| match target {
        Target::Book => Some(work::book_view(root, source)),
        Target::Page(n) => project().ok().and_then(|p| work::page_view(&p, n, source)),
        Target::Pages => None,
    };
    match result {
        Ok(source) if as_json => println!("{}", serde_json::to_string_pretty(&view(&source))?),
        Ok(source) => {
            let (path, version) = (path.display(), version(&source));
            if dry_run {
                println!(
                    "{}",
                    trf!(
                        "{path} を編集できます（まだ書き換えていません）。版は {version} です",
                        "{path} is valid to edit (dry run; not written). Resulting version: {version}"
                    )
                );
            } else {
                println!(
                    "{}",
                    trf!("{path} を書き換えました。版は {version} です", "Updated {path} (version {version})")
                );
            }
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
    let version = &done.version;
    match step {
        Step::Undo => println!(
            "{}",
            trf!(
                "{target}を元に戻しました。版は {version} です",
                "Undid the last edit to {target} (version {version})"
            )
        ),
        Step::Redo => println!(
            "{}",
            trf!("{target}をやり直しました。版は {version} です", "Redid edit to {target} (version {version})")
        ),
        Step::To(_) => println!(
            "{}",
            trf!("{target}を指定の版にしました。版は {version} です", "Restored {target} to version {version}")
        ),
    }
    done.notes.iter().for_each(|n| println!("  {n}"));
    let page = target.name();
    match step {
        Step::Undo => println!("{}", trf!("やり直すには: komagumi redo {page}", "To redo: komagumi redo {page}")),
        Step::Redo => println!("{}", trf!("元に戻すには: komagumi undo {page}", "To undo: komagumi undo {page}")),
        Step::To(_) => println!(
            "{}",
            trf!(
                "前の状態にするには: komagumi undo {page} --to {}",
                "To revert: komagumi undo {page} --to {}",
                done.from
            )
        ),
    }
    match target {
        Target::Page(n) => print_diagnostics(n, &show(&Project::open(root)?, n, &done.source)?.diagnostics),
        Target::Pages => println!("{}", stale_images()),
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
        println!(
            "{}",
            tr!(
                "履歴はまだありません。komagumi で編集または書き出しを行うと記録されます",
                "No history yet. History is recorded when you edit or export with komagumi"
            )
        );
    } else {
        for e in entries {
            let name = e.target.parse::<Target>().map_or(e.target.clone(), |t| t.to_string());
            let mark = if e.current { "*" } else { " " };
            let undone = if e.undone { tr!("（取り消し済み）", " (undone)") } else { "" };
            println!("{mark} {} {name} {}{undone}  {}", e.version, e.note, e.ago);
        }
        println!(
            "{}",
            tr!(
                "* が現在の状態です。戻すには: komagumi undo <ページ番号 | book | pages> --to <版>",
                "* marks the current version. To restore: komagumi undo <page | book | pages> --to <version>"
            )
        );
    }
    Ok(true)
}

fn record_fonts(root: &Path) -> anyhow::Result<bool> {
    let (project, _) = work::open(At { root, edition: None }, vec![])?;
    let changed = record(&project)?;
    let path = root.join(lock::LOCK_FILE);
    let path = path.display();
    if changed {
        println!("{}", trf!("{path} を更新しました", "Updated {path}"));
    } else {
        println!("{}", trf!("{path} に変更はありません", "{path} is unchanged"));
    }
    Ok(true)
}

/// `ja` か `en`
fn language(code: &str) -> Language {
    Language::ALL.into_iter().find(|l| l.code() == code).unwrap_or_default()
}

fn new(dir: &Path, language: &str) -> anyhow::Result<()> {
    starter::create(dir, None, self::language(language))?;
    println!("{}", trf!("{} に作品を作成しました", "Created a project in {}", dir.display()));
    // 空白のある名前でも、そのまま貼って動くようにする
    let dir = dir.display().to_string();
    let dir = if dir.contains(char::is_whitespace) { format!("\"{dir}\"") } else { dir };
    println!("{}", trf!("次は: komagumi -p {dir} render", "Next: komagumi -p {dir} render"));
    Ok(())
}
