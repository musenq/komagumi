# komagumi

AIと人が同じ原稿を扱えるマンガ組版ツール。イラストとセリフから、コマ割り、フキダシ、縦書きの写植までをコマンドだけで仕上げます。

![見本ページ](examples/sample/preview.png)

原稿は[TOMLファイル](examples/sample/pages/001.toml)です。Claude Codeなどが直接書き換えて、描いて、画像を見て直せます。

## ビルド

[Rust](https://rustup.rs/)が必要です。WindowsではVisual StudioのC++ビルドツールも必要です（rustupの案内に従えば入ります）。

```sh
cargo install --path crates/komagumi-cli
```

## 使い方

```sh
komagumi new my-manga             # 作品フォルダを作る
komagumi -p my-manga render       # 全ページを out/ に書き出す
komagumi -p my-manga render 1 --dpi 600 --bleed   # 印刷用（塗り足し込み）
komagumi format                   # 原稿の書き方
```

見本を描くには `komagumi -p examples/sample render`。

原稿の書き方は[format.md](crates/komagumi-core/src/format.md)にあります。

## 今できること

- 段と比率によるコマ割り。斜めの枠、断ち切り、多角形のコマ
- 画像の配置（注目点と拡大率）
- フキダシ：楕円、四角、文字だけ。大きさは文字量から自動で決まる
- 縦書き：縦中横、漢字がゴシックでかながアンチックの書体を内蔵。絵の上に置く文字には白フチを付けられる
- PNG書き出し（解像度と塗り足しを指定できる）
- 文字のはみ出し、収録のない文字、見せたい範囲の切れ、低解像度の画像などの注意表示

まだないもの：ルビ、トゲや雲のフキダシ、自動改行、PDF、MCP、編集画面。

## 構成

| crate | 役割 |
| --- | --- |
| `komagumi-core` | 原稿の読み込み、コマ割り、組版。結果は描画に依存しない「シーン」 |
| `komagumi-render` | シーンをPNGに描く |
| `komagumi-cli` | `komagumi` コマンド |

設計は[docs/design.md](docs/design.md)、次の作業は[docs/roadmap.md](docs/roadmap.md)にあります。

テストは `cargo test`。見本ページを基準画像と比べます。見た目を意図して変えたときは、`UPDATE_GOLDEN=1` を付けて実行すると基準画像を更新します。

## ライセンス

プログラムは[MIT](LICENSE-MIT)と[Apache-2.0](LICENSE-APACHE)のどちらかを選べます。

内蔵フォントは[SIL Open Font License 1.1](crates/komagumi-core/fonts)です。

- [しっぽりアンチック](https://github.com/fontdasu/ShipporiAntique)
- [Zen角ゴシック New](https://github.com/googlefonts/zen-kakugothic)
