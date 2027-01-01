# komagumi

AIと人が同じ原稿を扱えるマンガ組版ツール。イラストとセリフから、コマ割り、フキダシ、縦書きの写植までをコマンドだけで仕上げます。できたページは、画面でも直せます。

![見本ページ](examples/sample/preview.png)

原稿は[TOMLファイル](examples/sample/pages/001.toml)です。Claude Codeなどが直接書き換えて、描いて、画像を見て直せます。

初めて使う人は[説明書](docs/manual.md)へ。インストールから、最初の1ページ、AIへの頼み方、書き出しまでを順に説明しています。

## インストール

[Releases](https://github.com/musenq/komagumi/releases)から、Windows、macOS、Linux用のファイルをダウンロードできます。入れ方は[説明書](docs/manual.md#2-インストール)にあります。

自分でビルドするには、[Rust](https://rustup.rs/)が必要です。WindowsではVisual StudioのC++ビルドツールも必要です（rustupの案内に従えば入ります）。

```sh
cargo install --path crates/komagumi-cli      # komagumi コマンド
cargo install --path crates/komagumi-editor   # 編集画面
```

## 使い方

```sh
komagumi new my-manga             # 作品フォルダを作る
komagumi -p my-manga render       # 全ページを out/ に書き出す
komagumi -p my-manga export --for print-mono      # 印刷所に出すPSD（600dpi、塗り足し込み）
komagumi -p my-manga export       # 全ページを1冊のPDFにする
komagumi -p my-manga export --format epub   # 電子書籍（EPUB）にする
komagumi -p my-manga overview     # 全ページを見開きの形に並べた画像にする
komagumi -p my-manga check        # 文字のはみ出しなどを検査する（--json でAI向け）
komagumi -p my-manga show 1       # 計算後の位置を見る
komagumi -p my-manga apply 1 edits.json   # 編集命令をまとめて適用する
komagumi -p my-manga undo         # 編集を元に戻す（redo でやり直す、history で履歴を見る）
komagumi -p my-manga add          # ページを足す
komagumi -p my-manga move 5 2     # 5ページ目を2ページ目へ動かす（消すのは remove 3）
komagumi format                   # 原稿の書き方
komagumi schema page              # 原稿形式のJSON Schema（エディタの補完用）
```

確認用に、`render 1 --panel p2` でコマ1つを拡大し、`render 1 --ids` でコマとフキダシのIDを重ねられます。

見本を描くには `komagumi -p examples/sample render`。

できたページをマウスで直すには、`komagumi-editor my-manga` で編集画面を開きます。操作は[説明書](docs/manual.md#5-画面で直す)にあります。

原稿の全項目は[format.md](crates/komagumi-core/src/format.md)にあります。

## AIのアプリから使う（MCP）

`komagumi -p <作品フォルダ> mcp` が、標準入出力で動くMCPサーバーになります。Claude Codeなら、次のように登録します。

```sh
claude mcp add komagumi -- komagumi -p /path/to/my-manga mcp
```

設定ファイルに書くアプリでは、次のようにします。Windowsのパスは `C:\\Users\\…` のように `\` を2つ重ねます。

```json
{
  "mcpServers": {
    "komagumi": {
      "command": "komagumi",
      "args": ["-p", "/path/to/my-manga", "mcp"]
    }
  }
}
```

登録したら「1ページ目の3コマ目をもっと大きくして」のように頼めます。komagumiが読み書きするのは、指定した作品フォルダの中だけです（書体だけは、`komagumi.toml` に書けば外のものも使えます）。

## 今できること

- 段と比率によるコマ割り。斜めの枠、断ち切り、多角形のコマ
- 画像の配置（注目点、拡大率、左右反転）
- フキダシ：楕円、トゲ、雲、四角、文字だけ。大きさは文字量から自動で決まる
- 縦書き：縦中横、漢字がゴシックでかながアンチックの書体を内蔵。絵の上に置く文字には白フチを付けられる
- ルビ、文節で折る自動改行（禁則つき）、漢字とかなの書体の使い分け
- 英語の作品：横書き、左から右への読む向き、英語のコミック用の書体。大文字での組み、`**` での強調、フキダシの形に合わせた改行をする。英語の台本も読める
- 日本語の作品の英語版：絵とコマ割りを共通にして、セリフと、フキダシの位置や形だけを言葉ごとに持つ。本は右から左へ読む形のまま
- PNG、JPEG、WebP、PDFと、レイヤーの分かれたPSDの書き出し。印刷所に出すときは、塗り足し、トンボ、隠しノンブルを付けられ、白黒2値にもできる。白黒の絵はグレースケールになる。PDFの文字は文字のまま埋め込む。PSDをお絵描きソフトで開くことと、EPUBを電子書籍のアプリで開くことは、まだ試していない（未確認）
- 全ページを見開きの形に並べた一覧
- コメントを残したままの編集。人が先に直していたら上書きしない
- 編集の履歴。人とAIの編集も、ページを足す、動かす、消す操作も、元に戻してやり直せる
- フォントの記録。中身が変わったら知らせる
- 文字のはみ出し、隠れた文字、収録のない文字、見せたい範囲の切れ、低解像度の画像などの検査。直し方の候補も返す
- MCP：AIのアプリから、ページを足す、動かす、消す、読む、直す、検査する、描いて見る、書き出すまでができる
- 編集画面：セリフ、フキダシ、しっぽ、絵の位置と拡大率、枠から飛び出す人物、コマの境界、紙の大きさや書体などの設定を直す。AIが直すと、すぐに画面も変わる

## 構成

| crate | 役割 |
| --- | --- |
| `komagumi-core` | 原稿の読み込みと編集、コマ割り、組版、検査。結果は描画に依存しない「シーン」 |
| `komagumi-render` | シーンをPNG、PDF、PSDなどに書き出す |
| `komagumi-cli` | `komagumi` コマンド |
| `komagumi-editor` | 編集画面 |

設計は[docs/design.md](docs/design.md)、次の作業は[docs/roadmap.md](docs/roadmap.md)にあります。

テストは `cargo test`。見本ページを基準画像と比べます。見た目を意図して変えたときは、`UPDATE_GOLDEN=1` を付けて実行すると基準画像を更新します。

## ライセンス

プログラムは[MIT](LICENSE-MIT)と[Apache-2.0](LICENSE-APACHE)のどちらかを選べます。

内蔵フォントは[SIL Open Font License 1.1](crates/komagumi-core/fonts)です。

- [しっぽりアンチック](https://github.com/fontdasu/ShipporiAntique)
- [Zen角ゴシック New](https://github.com/googlefonts/zen-kakugothic)
- [Comic Neue](https://github.com/crozynski/comicneue)
- [Bangers](https://github.com/googlefonts/bangers)

自動の改行には、[BudouX](https://github.com/google/budoux)の学習済みデータ（[Apache-2.0](crates/komagumi-core/src/phrase/README.md)）を使っています。
