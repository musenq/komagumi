//! MCPサーバー。標準入出力で動き、作品フォルダの中だけを読み書きする。
//!
//! 標準出力は通信に使うので、ここから何も表示しない。

use komagumi_core::{tr, trf};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::bail;
use base64::Engine;
use komagumi_core::compose::{Guides, scene};
use komagumi_core::edit::{Edit, Request, apply_request, replace_page, version};
use komagumi_core::edit_book::{BookEdit, apply_book_request};
use komagumi_core::history::{self, Step, Target};
use komagumi_core::manuscript::{Language, Side};
use komagumi_core::pages::{Rearranged, move_page, remove_pages};
use komagumi_core::show::show;
use komagumi_core::{Project, activity, arrange, format_guide, lines, locale, schema, starter};
use komagumi_render::export::{Export, Recipient};
use komagumi_render::tone::Tone;
use komagumi_render::{Area, Format, Options, render};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListResourcesResult,
    PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, Resource,
    ResourceContents, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::work::{self, At, Kind, PageReport};

fn instructions() -> &'static str {
    tr!(
        "\
マンガ原稿（TOML）を組版するツールです。起動時に指定された1つの作品フォルダのみを操作します。
基本的な進め方:
1. 最初に get_format で原稿フォーマットを確認する（スタイル・色・フキダシ装飾は section に \"book\" を指定）
2. get_page で原稿と計算後のレイアウト座標を取得し、render_page で仕上がり画像を確認する（ids: true でID、grid: true で at のグリッドを重ねて表示可能）
3. apply_edits で編集する。version には直前に取得した版をそのまま渡す。テンプレートから新規作成する場合など全文を書き換える際は replace_page を使用し、原稿ファイルは直接書き換えない
4. check でエラーを0件にする。返される fixes の要素は apply_edits の edits にそのまま渡せる
5. 最後に必ず render_page で目視確認し、顔や手が隠れていないか・読む順が自然かを確かめる。複数ページある場合は render_overview で見開き全体の流れも確認する
全ページのセリフを一覧する場合は get_lines、表記の一括統一には replace_text を使用する。
編集を取り消す際は手動で書き戻さず undo を使用する。複数ページを戻す場合は get_history で履歴を確認する。
ページの追加は create_page、移動は move_page、削除は remove_page を使用する。途中に挿入する場合は末尾に追加してから移動する。いずれも undo（target: \"pages\"）で元に戻せる。
判型・スタイル・色・フキダシ装飾・影・ページ番号の変更には get_book と apply_book_edits を使用する。
locked が true のページは完成済みとして編集ロックされており、編集・削除は拒否される。修正が必要な場合はユーザーに理由を伝えてロック解除を依頼すること（自分で解除したりファイルを直接編集したりしない）。
日本語作品の英語版を作成する場合は、get_lines（edition: \"en\"）で原文（original）と未翻訳箇所を確認し、\
ページごとに apply_edits（edition: \"en\"）で text を訳文に更新する。確認時は check と render_page にも edition: \"en\" を指定する。これらの変更は英語版にのみ反映され、日本語版には影響しない。\
コマ割りと画像は共通のため、変更する場合は edition を指定せずに編集する。英語版のタイトルやフォント設定は get_format（section: \"book\"）を参照。
書き出しには export を使用する。PDFのほか、format で電子書籍（epub）・ページごとの画像・レイヤー分けPSDを出力できる。
フォーマット解説に記載の `komagumi check` 等のコマンドは、対応するMCPツールに読み替えて使用する。",
        "\
This tool lays out manga and comic manuscripts (TOML). It works only on the one project folder given at startup.
Basic steps:
1. First, read the manuscript format with get_format (for styles, colors, and balloon decoration, set section to \"book\")
2. Get the manuscript and the calculated positions with get_page, and look at the finished page with render_page (ids: true overlays the IDs, and grid: true overlays the grid for at)
3. Edit with apply_edits. Pass the version you got last as version. To rewrite a whole page, such as when starting from the template, use replace_page. Do not rewrite the manuscript files directly
4. Use check to bring the errors to 0. Items of the returned fixes can be passed as they are in edits of apply_edits
5. Always finish by looking at the page with render_page. Make sure that no face or hand is hidden and that the reading order is natural. With several pages, also check the flow of the spreads with render_overview
Use get_lines to list the dialogue of all pages, and replace_text to unify wording at once.
To cancel an edit, use undo instead of writing the old content back by hand. To go back on several pages, check the history with get_history.
Use create_page to add a page, move_page to move one, and remove_page to remove one. To insert a page in the middle, add it at the end and then move it. All of these can be undone with undo (target: \"pages\").
Use get_book and apply_book_edits to change the page size, styles, colors, balloon decoration, shadows, and page numbers.
A page with locked set to true is finished and locked, so editing and removing it is refused. If it needs a fix, tell the user why and ask them to unlock it (do not unlock it yourself or edit the file directly).
To make an English edition of a Japanese project, check the original text (original) and the untranslated lines with get_lines (edition: \"en\"), \
then set text to the translation page by page with apply_edits (edition: \"en\"). Also pass edition: \"en\" to check and render_page. These changes apply only to the English edition and do not affect the Japanese edition. \
The layout and images are shared, so edit without edition to change them. For the title and fonts of the English edition, see get_format (section: \"book\").
Use export to export the project. Besides PDF, format can make an e-book (epub), one image per page, or PSD files with layers.
When the format guide mentions commands such as `komagumi check`, use the matching MCP tool instead."
    )
}

const FORMAT_URI: &str = "komagumi://format";
const PAGE_SCHEMA_URI: &str = "komagumi://schema/page";
const BOOK_SCHEMA_URI: &str = "komagumi://schema/book";
const SCHEMA_MIME: &str = "application/schema+json";

/// 返す画像の長い辺（px）。これより大きくしても、AIが読むときに縮められる
const LONG_SIDE: f32 = 1500.0;
/// コマを拡大するときの解像度の上限
const MAX_DPI: f32 = 300.0;
const JPEG_QUALITY: u8 = 85;
/// 引数を読めなかったときに、rmcpが返す文の始まり
const UNREADABLE: &str = "failed to deserialize parameters:";
/// 一覧で、これより幅が狭いと絵の中身を見分けにくい（px）
const SMALL_PAGE: u32 = 180;

pub fn serve(root: &Path) -> anyhow::Result<()> {
    let server = Server { root: root.into(), busy: Arc::default() };
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        server.serve(rmcp::transport::stdio()).await?.waiting().await?;
        Ok(())
    })
}

struct Server {
    root: PathBuf,
    /// 仕事は1つずつ行う。同時に頼まれた編集が混ざらず、メモリも使いすぎない
    busy: Arc<Mutex<()>>,
}

// 何度も使う、引数の説明

fn edition() -> &'static str {
    tr!(
        "英語版を扱うときは en。省略すると、もとの作品",
        "en to work on the English edition. The original project if omitted"
    )
}

fn pages() -> &'static str {
    tr!("ページ番号。省略すると全ページ", "Page numbers. All pages if omitted")
}

fn page_version() -> &'static str {
    tr!(
        "読んだ時点の版。get_page、check、apply_edits が返す",
        "The version you read. get_page, check, and apply_edits return it"
    )
}

fn edits() -> &'static str {
    tr!(
        "上から順に適用する。1つでも失敗すると何も変わらない",
        "Applied from top to bottom. If any of them fails, nothing changes"
    )
}

fn dry_run() -> &'static str {
    tr!("真なら、確かめるだけで書き換えない", "If true, only checks the change without writing it")
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageArgs {
    #[schemars(description = tr!("ページ番号", "Page number"))]
    page: u32,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CheckArgs {
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = tr!(
        "印刷・製本向けのチェックも行うか（のど側の断ち切り、余白へのセリフはみ出し、ページ数、モノクロ解像度）",
        "Whether to also check for printing and binding (bleed on the spine side, text in the margins, page count, black and white resolution)"
    ))]
    #[serde(default)]
    print: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OverviewArgs {
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = tr!(
        "1ページ目の配置側（left / right）。右開きでは right で1-2、left で2-3が見開きになる。\n省略時は作品設定（komagumi.toml の first_side）",
        "Side of page 1 (left or right). For right-to-left reading, right makes pages 1-2 a spread and left makes 2-3 one.\nThe project settings are used if omitted (first_side in komagumi.toml)"
    ))]
    #[serde(default)]
    first_side: Option<Side>,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ApplyArgs {
    #[schemars(description = tr!("ページ番号", "Page number"))]
    page: u32,
    #[schemars(description = page_version())]
    version: String,
    #[schemars(description = edits())]
    edits: Vec<Edit>,
    #[schemars(description = dry_run())]
    #[serde(default)]
    dry_run: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplacePageArgs {
    #[schemars(description = tr!("ページ番号", "Page number"))]
    page: u32,
    #[schemars(description = page_version())]
    version: String,
    #[schemars(description = tr!("新しい原稿（TOML）の全文", "The whole new manuscript (TOML)"))]
    source: String,
    #[schemars(description = dry_run())]
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LinesArgs {
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = tr!(
        "この文を含むセリフだけを返す。ルビの読みと改行は無視して探す",
        "Returns only the lines that contain this text. Ruby and line breaks are ignored"
    ))]
    #[serde(default)]
    find: Option<String>,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceTextArgs {
    #[schemars(description = tr!(
        "探す文。ルビの読みと改行は無視して探し、ルビの付いた言葉は読みごと置き換える",
        "Text to find. Ruby and line breaks are ignored, and words with ruby are replaced together with the ruby"
    ))]
    find: String,
    #[schemars(description = tr!(
        "置き換える文。空なら消す。ルビも書ける",
        "Text to replace it with. If empty, the text is deleted. Ruby can be used"
    ))]
    replace: String,
    #[schemars(description = pages())]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = dry_run())]
    #[serde(default)]
    dry_run: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = tr!("フォーマット解説の取得セクション", "Section of the format guide to get"))]
enum Section {
    #[schemars(description = tr!("ページ原稿の記述方法", "How to write page manuscripts"))]
    Page,
    #[schemars(description = tr!(
        "komagumi.toml の記述方法（判型・余白・スタイル・色）",
        "How to write komagumi.toml (page size, margins, styles, colors)"
    ))]
    Book,
    #[schemars(description = tr!("自動検査のルールと修正方法", "Rules of the automatic check and how to fix problems"))]
    Check,
    #[schemars(description = tr!("編集コマンド・履歴・ページ操作", "Edit commands, history, and page operations"))]
    Edit,
    #[schemars(description = tr!("すべて", "Everything"))]
    All,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FormatArgs {
    #[schemars(description = tr!("取得するセクション（省略時は page）", "Section to get (page if omitted)"))]
    #[serde(default)]
    section: Option<Section>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ApplyBookArgs {
    #[schemars(description = tr!(
        "読んだ時点の版。get_book か apply_book_edits が返す",
        "The version you read. get_book and apply_book_edits return it"
    ))]
    version: String,
    #[schemars(description = edits())]
    edits: Vec<BookEdit>,
    #[schemars(description = dry_run())]
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateProjectArgs {
    #[schemars(description = tr!(
        "作品の言語（ja: 日本語［既定］、en: 英語／横書き・左開き・アメコミ判）",
        "Language of the project (ja: Japanese, en: English [default], with horizontal text, left-to-right reading, and US comic book size)"
    ))]
    #[serde(default)]
    language: Option<Language>,
    #[schemars(description = tr!("作品名（省略時はデフォルト名）", "Title of the project (a default title if omitted)"))]
    #[serde(default)]
    title: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreatePageArgs {
    #[schemars(description = tr!("ページ番号。省略すると最後に足す", "Page number. Added at the end if omitted"))]
    #[serde(default)]
    page: Option<u32>,
    #[schemars(description = tr!(
        "原稿（TOML）の全文。省略するとひな形になる",
        "The whole manuscript (TOML). A template is used if omitted"
    ))]
    #[serde(default)]
    source: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MovePageArgs {
    #[schemars(description = tr!("動かすページ番号", "Number of the page to move"))]
    page: u32,
    #[schemars(description = tr!(
        "動かすページの、読んだ時点の版。get_page、check、apply_edits が返す",
        "The version of the page to move, as you read it. get_page, check, and apply_edits return it"
    ))]
    version: String,
    #[schemars(description = tr!(
        "動かした後のページ番号。今あるページ番号のどれか",
        "Page number after the move. One of the existing page numbers"
    ))]
    to: u32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemovePageArgs {
    #[schemars(description = tr!("消すページ番号", "Number of the page to remove"))]
    page: u32,
    #[schemars(description = tr!(
        "消すページの、読んだ時点の版。get_page、check、apply_edits が返す",
        "The version of the page to remove, as you read it. get_page, check, and apply_edits return it"
    ))]
    version: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenderArgs {
    #[schemars(description = tr!("ページ番号", "Page number"))]
    page: u32,
    #[schemars(description = tr!("このIDのコマだけを拡大して描く", "Draw only the panel with this ID, enlarged"))]
    #[serde(default)]
    panel: Option<String>,
    #[schemars(description = tr!(
        "true の場合、コマ・フキダシのIDと保護領域（keepout）を重ねて表示する",
        "If true, overlays the IDs of panels and balloons and the protected areas (keepout)"
    ))]
    #[serde(default)]
    ids: bool,
    #[schemars(description = tr!(
        "true の場合、コマごとに at の座標グリッド（0.1刻み）を重ねて表示する",
        "If true, overlays a grid for at on each panel (steps of 0.1)"
    ))]
    #[serde(default)]
    grid: bool,
    #[schemars(description = tr!(
        "true の場合、印刷・製本時の安全領域（仕上がりから5mm、のど側10mm内側）を重ねて表示する",
        "If true, overlays the safe area for printing and binding (5 mm inside the trim, 10 mm on the spine side)"
    ))]
    #[serde(default)]
    safe: bool,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = tr!("書き出す形式", "Export format"))]
enum Output {
    #[schemars(description = tr!("1冊のPDF", "One PDF"))]
    #[default]
    Pdf,
    #[schemars(description = tr!("1冊の電子書籍（固定レイアウトのEPUB）", "One e-book (fixed-layout EPUB)"))]
    Epub,
    #[schemars(description = tr!("1ページずつのPNG", "One PNG per page"))]
    Png,
    #[schemars(description = tr!("1ページずつのJPEG", "One JPEG per page"))]
    #[serde(alias = "jpg")]
    Jpeg,
    #[schemars(description = tr!("1ページずつのWebP（劣化なし）", "One WebP per page (lossless)"))]
    Webp,
    #[schemars(description = tr!("1ページずつのPSD（レイヤー分け）", "One PSD per page (with layers)"))]
    Psd,
    #[schemars(description = tr!(
        "1ページずつの、レイヤーを1枚にまとめたPSD。印刷所に出すときに使う",
        "One PSD per page, flattened into one layer. For sending to a printer"
    ))]
    #[serde(rename = "psd-flat")]
    PsdFlat,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = tr!("提出先", "Recipient"))]
enum To {
    #[schemars(description = tr!(
        "印刷所に出す、白黒の本文。600dpiのグレースケールのPSD",
        "Printer, black and white pages. 600 dpi grayscale PSD"
    ))]
    PrintMono,
    #[schemars(description = tr!("印刷所に出す、カラーの本文。350dpiのPSD", "Printer, color pages. 350 dpi PSD"))]
    PrintColor,
    #[schemars(description = tr!("Amazonのペーパーバック。1冊のPDF", "Amazon paperback. One PDF"))]
    Kdp,
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = tr!("画像の色", "Colors of the images"))]
enum Ink {
    #[schemars(description = tr!("グレースケール", "Grayscale"))]
    Gray,
    #[schemars(description = tr!(
        "黒と白だけ（2値）。灰色は網点にする。dpi は600以上にする",
        "Black and white only (1-bit). Gray becomes halftone. Set dpi to 600 or more"
    ))]
    Bw,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportArgs {
    #[schemars(description = tr!(
        "提出先プリセット。指定すると形式・解像度・塗り足し・隠しノンブルが一括設定されるため、pages 以外は指定不可。\n印刷所入稿ではまずこれを指定し、入稿規定が異なる場合のみ個別オプションで調整する",
        "Recipient preset. It sets the format, resolution, bleed area, and hidden page numbers at once, so only pages can be used with it.\nFor a printer, try this first, and use the separate options only if the rules of the printer differ"
    ))]
    #[serde(default, rename = "for")]
    recipient: Option<To>,
    #[schemars(description = tr!(
        "出力形式（pdf / epub / png / jpeg / webp / psd / psd-flat、省略時は pdf）。epub は固定レイアウト電子書籍（作者・表紙は komagumi.toml、目次は各ページの layout.chapter から生成）。\npsd は画像・枠線・フキダシ・文字がレイヤー分けされ、ペイントソフトでの仕上げ加筆に使える（文字もラスタライズされる）",
        "Output format (pdf, epub, png, jpeg, webp, psd, or psd-flat; pdf if omitted). epub is a fixed-layout e-book (the author and cover come from komagumi.toml, and the contents from layout.chapter of each page).\npsd has separate layers for images, frames, balloons, and text, for finishing in paint software (text is also rasterized)"
    ))]
    #[serde(default)]
    format: Output,
    #[schemars(description = tr!(
        "画像解像度（10〜1200dpi、省略時は 150、psd は 350）。Web公開は 150、印刷用は 350 以上が目安。PDF・EPUBでは指定不可",
        "Image resolution (10 to 1200 dpi; 150 if omitted, 350 for psd). About 150 for the web and 350 or more for printing. Cannot be used with PDF or EPUB"
    ))]
    #[serde(default)]
    dpi: Option<f32>,
    #[schemars(description = tr!("対象ページ番号（省略時は全ページ）", "Page numbers (all pages if omitted)"))]
    #[serde(default)]
    pages: Vec<u32>,
    #[schemars(description = tr!("塗り足しを含める（印刷用）", "Include the bleed area (for printing)"))]
    #[serde(default)]
    bleed: bool,
    #[schemars(description = tr!(
        "トンボを付ける（印刷用・塗り足しも自動的に含まれる）",
        "Add crop marks (for printing; the bleed area is also included)"
    ))]
    #[serde(default)]
    marks: bool,
    #[schemars(description = tr!(
        "ページ番号が非表示のページに隠しノンブルを入れる（印刷用。ファイル名もノンブル基準になり out/print に出力）",
        "Add hidden page numbers to pages that show no number (for printing; files are also named after the page numbers and saved in out/print)"
    ))]
    #[serde(default)]
    hidden_numbers: bool,
    #[schemars(description = tr!("カラーモード（省略時は元のまま）", "Color mode (unchanged if omitted)"))]
    #[serde(default)]
    color: Option<Ink>,
    #[schemars(description = tr!(
        "PDF・EPUB専用。true で画像を無劣化のまま埋め込む（ファイルサイズ増）。省略時は高画質JPEGを使用。\nKindle向けEPUBではJPEGのみ対応のため true にしないこと",
        "Only for PDF and EPUB. If true, images are embedded without loss (larger file). High-quality JPEG is used if omitted.\nDo not set it to true for a Kindle EPUB, which supports only JPEG"
    ))]
    #[serde(default)]
    lossless: bool,
    #[schemars(description = tr!(
        "EPUB専用のページ画像の高さ（px、省略時は 2560）",
        "Only for EPUB. Height of the page images (px; 2560 if omitted)"
    ))]
    #[serde(default)]
    height: Option<u32>,
    #[schemars(description = edition())]
    #[serde(default)]
    edition: Option<Language>,
}

/// 履歴の対象。ページ番号は、数で渡しても読めるようにする
fn target<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Target, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Name {
        Page(u32),
        Text(String),
    }
    match Name::deserialize(d)? {
        Name::Page(n) => Ok(Target::Page(n)),
        Name::Text(s) => s.parse().map_err(serde::de::Error::custom),
    }
}

fn some_target<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Target>, D::Error> {
    target(d).map(Some)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HistoryArgs {
    #[schemars(description = tr!(
        "ページ番号（\"6\" など）、\"book\"（komagumi.toml）、\"pages\"（ページの並び）のどれか。省略すると作品全体",
        "A page number (such as \"6\"), \"book\" (komagumi.toml), or \"pages\" (the page order). The whole project if omitted"
    ))]
    #[serde(default, deserialize_with = "some_target")]
    #[schemars(with = "Option<String>")]
    target: Option<Target>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UndoArgs {
    #[schemars(description = tr!(
        "ページ番号（\"6\" など）、\"book\"（komagumi.toml）、\"pages\"（ページを足す、動かす、消す操作）のどれか",
        "A page number (such as \"6\"), \"book\" (komagumi.toml), or \"pages\" (adding, moving, and removing pages)"
    ))]
    #[serde(deserialize_with = "target")]
    #[schemars(with = "String")]
    target: Target,
    #[schemars(description = tr!(
        "読んだ時点の版。get_page、get_book、apply_edits、undo などが返す。\"pages\" の版は move_page、remove_page、\nget_history が返す",
        "The version you read. get_page, get_book, apply_edits, undo, and others return it. For \"pages\", move_page, remove_page,\nand get_history return it"
    ))]
    version: String,
    #[schemars(description = tr!(
        "この版にする。get_history で分かる。省略すると、1つ前の状態に戻す",
        "Go to this version, as shown by get_history. Goes back one step if omitted"
    ))]
    #[serde(default)]
    to: Option<String>,
}

/// 書き方の説明から、頼まれた所を取り出す。1度に返す量を減らすため
fn guide(section: Section) -> String {
    let whole = format_guide();
    let heading = match section {
        Section::All => return whole.into(),
        Section::Page => "pages/001.toml",
        Section::Book => "komagumi.toml",
        // format.md と format.en.md の見出し
        Section::Check => tr!("検査と修正", "Check and fix"),
        Section::Edit => tr!("編集コマンド", "Edit commands"),
    };
    let mut parts = whole.split("\n## ");
    let intro = parts.next().unwrap_or_default();
    let Some(body) = parts.find(|p| p.starts_with(heading)) else { return whole.into() };
    let intro = if section == Section::Page { format!("{intro}\n") } else { String::new() };
    trf!(
        "{intro}## {body}\n---\nその他のセクションは section を指定して取得できます: page（ページ原稿）、book（komagumi.toml：スタイル・色など）、\
         check（自動検査のルール）、edit（編集コマンド）\n",
        "{intro}## {body}\n---\nSet section to get the other parts: page (page manuscripts), book (komagumi.toml: styles, colors, etc.), check (rules of the automatic check), edit (edit commands)\n"
    )
}

type Answer = anyhow::Result<CallToolResult>;

fn text(value: &Value) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(value.to_string())])
}

/// 説明と、JPEGの画像
fn picture(about: &Value, jpeg: &[u8]) -> CallToolResult {
    let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
    CallToolResult::success(vec![ContentBlock::text(about.to_string()), ContentBlock::image(data, "image/jpeg")])
}

/// 並べ替えた結果。番号が変わったので、続けて編集するときに迷わないよう一覧も返す
fn rearranged(done: &Rearranged) -> CallToolResult {
    let moved: Vec<_> = done.renumbered.iter().map(|[from, to]| json!({ "from": from, "to": to })).collect();
    text(&json!({ "version": done.version, "all_pages": done.pages, "renumbered": moved }))
}

fn failure(message: impl Into<String>) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

/// 結果に書いてあるページ番号
fn made_page(done: &CallToolResult) -> Option<u32> {
    let result: Value = serde_json::from_str(&done.content.first()?.as_text()?.text).ok()?;
    u32::try_from(result.get("page")?.as_u64()?).ok()
}

#[tool_router]
impl Server {
    /// 描画の間も通信が止まらないよう、別のスレッドで行う
    async fn run(&self, job: impl FnOnce(&Path) -> Answer + Send + 'static) -> CallToolResult {
        let (root, busy) = (self.root.clone(), self.busy.clone());
        let work = move || {
            // 前の仕事が途中で落ちていても、守るデータはないので続けてよい
            let _busy = busy.lock().unwrap_or_else(PoisonError::into_inner);
            job(&root)
        };
        match tokio::task::spawn_blocking(work).await {
            Ok(Ok(result)) => result,
            Ok(Err(e)) => failure(format!("{e:#}")),
            Err(e) => failure(trf!("処理が途中で止まりました: {e}", "The work stopped partway: {e}")),
        }
    }

    #[tool(
        description = tr!(
            "原稿（TOML）のフォーマット解説を返す。編集前に1度参照する。section 省略時はページ原稿、book で \
             komagumi.toml（スタイルと色）、check で検査ルール、edit で編集コマンドの解説を取得できる",
            "Returns the guide to the manuscript format (TOML). Read it once before editing. Without \
             section, it covers page manuscripts; book covers komagumi.toml (styles and colors), check \
             covers the check rules, and edit covers the edit commands"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_format(&self, Parameters(FormatArgs { section }): Parameters<FormatArgs>) -> String {
        guide(section.unwrap_or(Section::Page))
    }

    #[tool(
        description = tr!(
            "開いている作品フォルダに、1ページのひな形を作る。英語の作品は language を en にする。すでに作品\
             があるときは何も変えずに失敗する",
            "Creates a starter project with one page in the open project folder. For a comic in English, set \
             language to en. If there is already a project, it fails and changes nothing"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_project(&self, Parameters(args): Parameters<CreateProjectArgs>) -> CallToolResult {
        self.run(move |root| {
            starter::create(root, args.title.as_deref(), args.language.unwrap_or_else(locale::language))?;
            Ok(text(&json!({ "created": root.display().to_string(), "pages": Project::open(root)?.page_numbers()? })))
        })
        .await
    }

    #[tool(
        description = tr!(
            "ページを1つ足し、計算後の位置と検査結果を返す。source に原稿の全文を書けば、1回で組める。今ある\
             ページは書き換えない",
            "Adds one page and returns the calculated positions and check results. Put a full manuscript in \
             source to lay out the page in one call. Existing pages are not overwritten"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn create_page(&self, Parameters(args): Parameters<CreatePageArgs>) -> CallToolResult {
        self.run(move |root| {
            let (project, page) = work::add_page(root, args.page, args.source.as_deref())?;
            Ok(text(&serde_json::to_value(show(&project, page, &project.page_source(page)?)?)?))
        })
        .await
    }

    #[tool(
        description = tr!(
            "ページを to の位置へ動かし、間のページの番号をずらす。番号が変わったページ（renumbered）と、並び\
             の版（version）を返す。戻すときは undo の target に \"pages\"、version にこの版を渡す",
            "Moves a page to position to and renumbers the pages in between. Returns the renumbered pages \
             (renumbered) and the version of the page order (version). To undo, call undo with target \
             \"pages\" and this version"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn move_page(&self, Parameters(args): Parameters<MovePageArgs>) -> CallToolResult {
        self.run(move |root| {
            let MovePageArgs { page, version, to } = args;
            let project = Project::open(root)?;
            Ok(match move_page(&project, page, to, Some(&version)) {
                Ok(done) => rearranged(&done),
                Err(e) => failure(work::refusal(&e, |s| work::page_view(&project, page, s)).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = tr!(
            "ページを1つ消し、続きの番号を詰める。番号が変わったページ（renumbered）と、並びの版（version）を\
             返す。戻すときは undo の target に \"pages\"、version にこの版を渡す",
            "Removes one page and closes the gap in the page numbers. Returns the renumbered pages \
             (renumbered) and the version of the page order (version). To undo, call undo with target \
             \"pages\" and this version"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn remove_page(&self, Parameters(args): Parameters<RemovePageArgs>) -> CallToolResult {
        self.run(move |root| {
            let RemovePageArgs { page, version } = args;
            let project = Project::open(root)?;
            Ok(match remove_pages(&project, &[page], Some(&version)) {
                Ok(done) => rearranged(&done),
                Err(e) => failure(work::refusal(&e, |s| work::page_view(&project, page, s)).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = tr!(
            "作品全体の設定（komagumi.toml）のソース（source）、版、利用可能なスタイル一覧、ページ一覧を返す",
            "Returns the source of the project settings (komagumi.toml), its version, the available styles, \
             and the list of pages"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_book(&self) -> CallToolResult {
        self.run(|root| Ok(text(&work::book_view(root, &work::read_book(root)?)))).await
    }

    #[tool(
        description = tr!(
            "作品全体の設定（作品名・判型・余白・スタイル）を編集する。全ページに影響するため、全ページの検査\
             結果（check）も返す。いずれかのページが読み込めなくなる変更は拒否する",
            "Edits the settings of the whole project (title, page size, margins, styles). Because this \
             affects every page, the check results of all pages (check) are also returned. A change that \
             would make any page unreadable is refused"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn apply_book_edits(&self, Parameters(args): Parameters<ApplyBookArgs>) -> CallToolResult {
        self.run(move |root| {
            let ApplyBookArgs { version, edits, dry_run } = args;
            Ok(match apply_book_request(root, &Request { version, edits }, dry_run) {
                Ok(source) => {
                    let mut view = work::book_view(root, &source);
                    let pages = view["all_pages"].as_array().is_some_and(|p| !p.is_empty());
                    // 書き換えていないときの検査は、前の設定の結果になってしまう
                    if pages && !dry_run {
                        view["check"] = serde_json::to_value(work::check(At { root, edition: None }, vec![], false)?)?;
                    }
                    text(&view)
                }
                Err(e) => failure(work::refusal(&e, |s| Some(work::book_view(root, s))).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = tr!(
            "ページの原稿（source）と版（version）、コマとフキダシの計算後の位置（mm）、検査結果を返す",
            "Returns the manuscript of a page (source), its version, the calculated positions of panels and \
             balloons (mm), and the check results"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_page(&self, Parameters(PageArgs { page, edition }): Parameters<PageArgs>) -> CallToolResult {
        self.run(move |root| {
            let project = Project::open_as(root, edition)?;
            let source = project.page_source(page)?;
            // 書き間違いで組めないときも、直せるように原稿は返す
            let mut result = match show(&project, page, &source) {
                Ok(view) => serde_json::to_value(view)?,
                Err(e) => json!({ "page": page, "version": version(&source), "error": e.to_string() }),
            };
            result["source"] = source.into();
            result["all_pages"] = json!(project.page_numbers()?);
            Ok(text(&result))
        })
        .await
    }

    #[tool(
        description = tr!(
            "ページに編集命令をまとめて適用し、新しい版と計算後の位置、検査結果を返す。1つでも失敗すると何も\
             変わらない。版が違うときは拒否し、今の内容を返す",
            "Applies a batch of edit commands to a page and returns the new version, the calculated \
             positions, and the check results. If any command fails, nothing changes. If the version does \
             not match, the edit is refused and the current content is returned"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn apply_edits(&self, Parameters(args): Parameters<ApplyArgs>) -> CallToolResult {
        self.run(move |root| {
            let ApplyArgs { page, version, edits, dry_run, edition } = args;
            let project = Project::open_as(root, edition)?;
            Ok(match apply_request(&project, page, &Request { version, edits }, dry_run) {
                Ok(source) => text(&serde_json::to_value(show(&project, page, &source)?)?),
                Err(e) => failure(work::refusal(&e, |s| work::page_view(&project, page, s)).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = tr!(
            "ページの原稿の全文を source に置き換え、新しい版と計算後の位置、検査結果を返す。ひな形から組み始\
             めるときや、大きく作り直すときに使う。undo で戻せる。読めない原稿や、版が違うときは拒否し、何も\
             変えない",
            "Replaces the whole manuscript of a page with source and returns the new version, the calculated \
             positions, and the check results. Use it to start from the template or to rebuild a page. It \
             can be undone with undo. An unreadable manuscript or a version that does not match is refused, \
             and nothing changes"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn replace_page(&self, Parameters(args): Parameters<ReplacePageArgs>) -> CallToolResult {
        self.run(move |root| {
            let ReplacePageArgs { page, version, source, dry_run } = args;
            let project = Project::open(root)?;
            Ok(match replace_page(&project, page, &version, &source, dry_run) {
                Ok(()) => text(&serde_json::to_value(show(&project, page, &source)?)?),
                Err(e) => failure(work::refusal(&e, |s| work::page_view(&project, page, s)).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = tr!(
            "全ページ（pages で絞れる）のセリフを、読む順に返す。話の流れや、言葉づかい、表記のゆれを確かめる\
             ときに使う。find に文を渡すと、それを含むものだけを返す",
            "Returns the dialogue of all pages (or only pages) in reading order. Use it to check the flow of \
             the story, the voices, and the consistency of wording. Pass text in find to get only the lines \
             that contain it"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_lines(&self, Parameters(LinesArgs { pages, find, edition }): Parameters<LinesArgs>) -> CallToolResult {
        self.run(move |root| {
            let (project, pages) = work::open(At { root, edition }, pages)?;
            Ok(text(&json!({ "pages": lines::lines(&project, &pages, find.as_deref())? })))
        })
        .await
    }

    #[tool(
        description = tr!(
            "全ページ（pages で絞れる）のセリフの言葉を、まとめて置き換える。人の名前や表記をそろえるときに使\
             う。先に dry_run で確かめるとよい。ページごとに、変えたセリフと新しい版を返す。編集ロック中なの\
             で変えなかったページは locked に入る。undo で、ページごとに戻せる",
            "Replaces words in the dialogue of all pages (or only pages) at once. Use it to unify names and \
             spelling. Trying dry_run first is recommended. Returns the changed lines and the new version of \
             each page. Pages left unchanged because they are locked are listed in locked. Each page can be \
             undone with undo"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn replace_text(&self, Parameters(args): Parameters<ReplaceTextArgs>) -> CallToolResult {
        self.run(move |root| {
            let ReplaceTextArgs { find, replace, pages, dry_run, edition } = args;
            let (project, pages) = work::open(At { root, edition }, pages)?;
            Ok(text(&serde_json::to_value(lines::replace(&project, &pages, &find, &replace, dry_run)?)?))
        })
        .await
    }

    #[tool(
        description = tr!(
            "編集の履歴を新しい順に返す（最大50件）。人が直接書き換えた分も入る。current が今の状態、undone \
             は取り消し済み。version を undo の to に渡すと、その状態にできる",
            "Returns the edit history, newest first (up to 50 entries), including changes a person made \
             directly. current marks the current state, and undone marks edits that were undone. Pass \
             version to to of undo to go to that state"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_history(&self, Parameters(HistoryArgs { target }): Parameters<HistoryArgs>) -> CallToolResult {
        self.run(move |root| {
            Project::open(root)?;
            let entries = history::list(root, target);
            Ok(text(&json!({ "total": entries.len(), "entries": entries.iter().take(50).collect::<Vec<_>>() })))
        })
        .await
    }

    #[tool(
        description = tr!(
            "編集を元に戻す。to を省くと1つ前の状態に、to に版を渡すとその状態にする。まとめて適用した編集は、\
             まとめて戻る。取り消した編集（undone）と戻す前の版（previous_version）を返し、to に \
             previous_version を渡せばやり直せる。版が違うときは拒否し、今の内容を返す",
            "Undoes an edit. Without to, it goes back one step; with a version in to, it goes to that state. \
             Edits applied as a batch are undone together. Returns the undone edits (undone) and the version \
             before undoing (previous_version); pass previous_version in to to redo. If the version does not \
             match, it is refused and the current content is returned"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn undo(&self, Parameters(args): Parameters<UndoArgs>) -> CallToolResult {
        self.run(move |root| {
            let UndoArgs { target, version, to } = args;
            let step = to.as_deref().map_or(Step::Undo, Step::To);
            let view = |source: &str| match target {
                Target::Book => Some(work::book_view(root, source)),
                Target::Page(n) => work::page_view(&Project::open(root).ok()?, n, source),
                Target::Pages => Some(json!({ "all_pages": Project::open(root).ok()?.page_numbers().ok()? })),
            };
            Ok(match history::travel(root, target, Some(&version), step) {
                Ok(done) => {
                    let mut result = view(&done.source).unwrap_or_default();
                    result["version"] = done.version.into();
                    result["undone"] = json!(done.notes);
                    result["previous_version"] = done.from.into();
                    if target == Target::Book {
                        result["check"] =
                            serde_json::to_value(work::check(At { root, edition: None }, vec![], false)?)?;
                    }
                    text(&result)
                }
                Err(e) => failure(work::refusal(&e, view).to_string()),
            })
        })
        .await
    }

    #[tool(
        description = tr!(
            "原稿を自動検査し、エラーと警告を対象IDおよび修正候補（fixes）付きで返す",
            "Checks the manuscript and returns errors and warnings with the ID of the target and suggested \
             fixes (fixes)"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn check(&self, Parameters(CheckArgs { pages, print, edition }): Parameters<CheckArgs>) -> CallToolResult {
        self.run(move |root| Ok(text(&serde_json::to_value(work::check(At { root, edition }, pages, print)?)?))).await
    }

    #[tool(
        description = tr!(
            "ページを描画して画像で返す（ファイルには保存しない）。panel で特定コマを拡大でき、ids でID、\
             grid で at のグリッドを重ねて表示できる",
            "Draws a page and returns it as an image (nothing is saved to a file). panel enlarges one panel, \
             ids overlays the IDs, and grid overlays the grid for at"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn render_page(&self, Parameters(args): Parameters<RenderArgs>) -> CallToolResult {
        self.run(move |root| {
            let RenderArgs { page, panel, ids, grid, safe, edition } = args;
            let project = Project::open_as(root, edition)?;
            let source = project.page_source(page)?;
            let a = arrange(&project, &project.parse_page(page, &source)?)?;
            let shown = match &panel {
                Some(id) => a.area_of(id)?,
                None => [0.0, 0.0, a.size[0], a.size[1]],
            };
            let long = (shown[2] - shown[0]).max(shown[3] - shown[1]);
            let dpi = (LONG_SIDE / long * 25.4).min(MAX_DPI);
            let scene = scene(a, Guides { ids, grid, safe })?;
            let image = render(&scene, Options { dpi, area: Area::Rect(shown) })?.jpeg(JPEG_QUALITY)?;
            let problems: Vec<_> = scene.diagnostics.iter().map(ToString::to_string).collect();
            let about = json!({
                "page": page,
                "version": version(&source),
                "shown_mm": shown.map(|v| komagumi_core::edit::round(v, 1)),
                "diagnostics": problems,
            });
            Ok(picture(&about, &image))
        })
        .await
    }

    #[tool(
        description = tr!(
            "全ページ（pages で絞れる）を見開きの形に並べた1枚の画像を返す。ファイルには保存しない。ページを\
             またいだ流れ、コマ割りの変化、めくりを確かめるときに使う。文字や細かい所は render_page で見る",
            "Returns one image with all pages (or only pages) laid out as spreads. Nothing is saved to a \
             file. Use it to check the flow across pages, the variety of layouts, and the page turns. For \
             text and fine details, use render_page"
        ),
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn render_overview(&self, Parameters(args): Parameters<OverviewArgs>) -> CallToolResult {
        self.run(move |root| {
            let fit = |[w, h]: [f32; 2]| (LONG_SIDE / w.max(h) * 25.4).min(MAX_DPI);
            let OverviewArgs { pages, first_side, edition } = args;
            let done = work::overview(At { root, edition }, pages, first_side, fit)?;
            let mut about = json!({
                "pages": done.pages.iter().map(|p| p.page).collect::<Vec<_>>(),
                "complete": done.pages.iter().all(|p| work::complete(&p.diagnostics)),
            });
            if done.page_width < SMALL_PAGE {
                about["note"] = tr!(
                    "1ページが小さいので、pages で範囲を絞ると見やすくなります",
                    "Each page is small. Limit the range with pages to see it better"
                )
                .into();
            }
            Ok(picture(&about, &done.image.jpeg(JPEG_QUALITY)?))
        })
        .await
    }

    #[tool(
        description = tr!(
            "作品を out/ に書き出す。省略時は1冊のPDF（out/book.pdf）、format に epub で電子書籍（\
             out/book.epub）、png / jpeg / webp / psd でページごとの画像（out/001.png 等）を出力する。psd は\
             レイヤー分けされペイントソフトで加筆可能。印刷所入稿やAmazon KDPペーパーバックの場合は for に提\
             出先プリセットを指定する。英語版（edition: \"en\"）は out/en に出力され、既存の出力ファイルは上\
             書きされる",
            "Exports the project to out/. By default it makes one PDF (out/book.pdf); set format to epub for \
             an e-book (out/book.epub), or to png, jpeg, webp, or psd for one image per page (out/001.png \
             and so on). psd has layers, so it can be finished in paint software. For a printer or an Amazon \
             KDP paperback, set the recipient preset in for. The English edition (edition: \"en\") goes to \
             out/en. Existing output files are overwritten"
        ),
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn export(&self, Parameters(args): Parameters<ExportArgs>) -> CallToolResult {
        self.run(move |root| {
            let ExportArgs {
                recipient,
                format,
                dpi,
                pages,
                bleed,
                marks,
                hidden_numbers,
                color,
                lossless,
                height,
                edition,
            } = args;
            let at = At { root, edition };
            let image = match format {
                Output::Pdf | Output::Epub => None,
                Output::Png => Some(Format::Png),
                Output::Jpeg => Some(Format::Jpeg),
                Output::Webp => Some(Format::Webp),
                Output::Psd => Some(Format::Psd),
                Output::PsdFlat => Some(Format::PsdFlat),
            };
            let out = at.project()?.out();
            let tone = match color {
                None => Tone::Full,
                Some(Ink::Gray) => Tone::Gray,
                Some(Ink::Bw) => Tone::Bw,
            };
            let how = if let Some(to) = recipient {
                let more = dpi.is_some() || height.is_some() || color.is_some();
                if more || image.is_some() || format == Output::Epub || bleed || marks || hidden_numbers || lossless {
                    bail!(tr!(
                        "for を指定すると他の出力設定はすべてプリセットで決まります。pages 以外の項目を外すか、for を外してください。何も書き出していません",
                        "With for, the preset decides all other export settings. Remove everything except pages, or remove for. Nothing was exported"
                    ));
                }
                let to = match to {
                    To::PrintMono => Recipient::PrintMono,
                    To::PrintColor => Recipient::PrintColor,
                    To::Kdp => Recipient::Kdp,
                };
                Export::to(to, &out)
            } else if let Some(format) = image {
                if dpi.is_some_and(|dpi| !(10.0..=1200.0).contains(&dpi)) {
                    bail!(tr!(
                        "dpi は 10〜1200 の範囲で指定してください。何も書き出していません",
                        "dpi must be from 10 to 1200. Nothing was exported"
                    ));
                }
                let kind = work::image_kind(format, dpi, lossless, height)?;
                work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
            } else {
                if dpi.is_some() {
                    bail!(tr!(
                        "dpi は画像形式でのみ指定できます。電子書籍の解像度は height で指定するか、画像にする場合は format に png / jpeg / webp / psd を指定してください",
                        "dpi can only be used with image formats. For an e-book, set the resolution with height; to make images, set format to png, jpeg, webp, or psd"
                    ));
                }
                let kind = work::book_kind(format == Output::Epub, lossless, height)?;
                work::printed(Export::new(kind, out), bleed, marks, hidden_numbers, tone)
            };
            let kind = how.kind;
            let done = work::export(at, pages, how)?;
            let complete = done.complete();
            let mut files = done.files.iter().map(|f| work::location(root, f));
            let mut result = match kind {
                Kind::Pdf { .. } | Kind::Epub { .. } => files.next().unwrap_or_default(),
                Kind::Pages { .. } => json!({ "files": files.collect::<Vec<_>>() }),
            };
            result["complete"] = complete.into();
            result["pages"] = serde_json::to_value(done.pages.into_iter().map(PageReport::from).collect::<Vec<_>>())?;
            if !done.notes.is_empty() {
                result["notes"] = done.notes.into();
            }
            if !complete {
                result["note"] = tr!(
                    "読めない画像があり、欠けたまま書き出しました。diagnostics を見てください",
                    "Some images could not be read and are missing from the export. See diagnostics"
                ).into();
            }
            Ok(text(&result))
        })
        .await
    }
}

/// ツールの名前。編集画面にも、AIが何をしているかとして出る
fn title(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "get_format" => tr!("フォーマットを確認", "Read the format guide"),
        "create_project" => tr!("作品を作る", "Create a project"),
        "create_page" => tr!("ページを足す", "Add a page"),
        "move_page" => tr!("ページを動かす", "Move a page"),
        "remove_page" => tr!("ページを消す", "Remove a page"),
        "get_book" => tr!("作品設定を取得", "Read the project settings"),
        "apply_book_edits" => tr!("作品設定を編集", "Edit the project settings"),
        "get_page" => tr!("ページを読む", "Read a page"),
        "apply_edits" => tr!("ページを編集する", "Edit a page"),
        "replace_page" => tr!("ページを書き直す", "Rewrite a page"),
        "get_lines" => tr!("セリフを読む", "Read the dialogue"),
        "replace_text" => tr!("セリフを置き換える", "Replace text in the dialogue"),
        "get_history" => tr!("履歴を見る", "Read the history"),
        "undo" => tr!("元に戻す", "Undo"),
        "check" => tr!("自動検査を実行", "Run the check"),
        "render_page" => tr!("ページを描画", "Draw a page"),
        "render_overview" => tr!("全ページを並べて見る", "View all pages side by side"),
        "export" => tr!("書き出しを実行", "Export"),
        _ => return None,
    })
}

/// ツールの一覧。`#[tool]` には決まった文しか書けない名前を、今の言葉で入れる
fn tools() -> ToolRouter<Server> {
    let mut router = Server::tool_router();
    for (name, route) in &mut router.map {
        if let Some(about) = &mut route.attr.annotations {
            about.title = title(name).map(Into::into);
        }
    }
    router
}

#[tool_handler(router = tools())]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_server_info(Implementation::new("komagumi", env!("CARGO_PKG_VERSION")))
            .with_instructions(instructions())
    }

    /// 引数の書き間違いは、通信のエラーではなくツールの結果として返す。AIが読んで直せるようにするため
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let router = tools();
        let tool = router.get(&request.name);
        // 編集画面に、AIが操作していることを知らせる
        let about = tool.and_then(|t| t.annotations.as_ref());
        let edits = about.is_some_and(|a| a.read_only_hint == Some(false)) && request.name != "export";
        let title = about.and_then(|a| a.title.clone());
        let page = request.arguments.as_ref().and_then(|a| {
            // 動かすときは、動かした先。戻すときの対象は、数か、数の文字
            let page = [a.get("to").filter(|_| request.name == "move_page"), a.get("page"), a.get("target")];
            let page = page.into_iter().flatten().next()?;
            page.as_u64().or_else(|| page.as_str()?.parse().ok()).and_then(|n| u32::try_from(n).ok())
        });
        let mut working = title.and_then(|title| activity::start(&self.root, &title, page, edits));
        let result = router.call(ToolCallContext::new(self, request, context)).await;
        // 最後に足したページの番号は、終わってから分かる
        if let (None, Some(working), Ok(CallToolResponse::Complete(done))) = (page, &mut working, &result)
            && let Some(page) = made_page(done)
        {
            working.on(page);
        }
        // 引数の書き間違いは、ライブラリが英語の決まった文にするので、何も変えていないことも書き足す
        let Ok(CallToolResponse::Complete(done)) = &result else { return result };
        let said = done.content.first().and_then(|c| c.as_text()).map(|t| t.text.as_str());
        let wrong = said.filter(|_| done.is_error == Some(true)).and_then(|t| t.strip_prefix(UNREADABLE));
        match wrong {
            Some(reason) => Ok(failure(trf!(
                "引数が正しくありません: {}。何も変えていません",
                "The arguments are not valid: {}. Nothing was changed",
                reason.trim()
            ))
            .into()),
            None => result,
        }
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let resource = |uri, name, title, about, mime| {
            Resource::new(uri, name).with_title(title).with_description(about).with_mime_type(mime)
        };
        Ok(ListResourcesResult::with_all_items(vec![
            resource(
                FORMAT_URI,
                "format",
                tr!("原稿フォーマット解説", "Manuscript format guide"),
                tr!(
                    "原稿（TOML）の記述方法、自動検査のルール、編集コマンド",
                    "How to write the manuscript (TOML), the check rules, and the edit commands"
                ),
                "text/markdown",
            ),
            resource(
                PAGE_SCHEMA_URI,
                "page-schema",
                tr!("ページのJSON Schema", "JSON Schema of a page"),
                tr!("pages/NNN.toml の項目と型", "The keys and types of pages/NNN.toml"),
                SCHEMA_MIME,
            ),
            resource(
                BOOK_SCHEMA_URI,
                "book-schema",
                tr!("設定のJSON Schema", "JSON Schema of the settings"),
                tr!("komagumi.toml の項目と型", "The keys and types of komagumi.toml"),
                SCHEMA_MIME,
            ),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let (body, mime) = match request.uri.as_str() {
            FORMAT_URI => (format_guide().to_string(), "text/markdown"),
            PAGE_SCHEMA_URI => (schema::page().to_value().to_string(), SCHEMA_MIME),
            BOOK_SCHEMA_URI => (schema::book().to_value().to_string(), SCHEMA_MIME),
            uri => return Err(ErrorData::resource_not_found(trf!("{uri} はありません", "{uri} does not exist"), None)),
        };
        Ok(ReadResourceResult::new(vec![ResourceContents::text(body, request.uri).with_mime_type(mime)]).into())
    }
}
