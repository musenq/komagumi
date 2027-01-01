# komagumi

AIと人が同じ原稿ファイルを扱えるマンガ組版ツールです。イラストとセリフを用意すれば、コマ割り・フキダシ配置・縦書き写植から、PDF・EPUB・PSDの書き出しまでを、コマンドまたはAIから行えます。

![見本ページ](https://raw.githubusercontent.com/musenq/komagumi/main/examples/sample/preview.png)

このパッケージには、`komagumi` コマンドとMCPサーバーが入っています。Windows（x64）、macOS、Linux（x64）で動きます。マウスで編集できるGUIエディタは、[GitHub Releases](https://github.com/musenq/komagumi/releases)からダウンロードしてください。

## AIクライアントから使う

お使いのクライアントに合わせて、次のどれかを実行します。

```sh
# Claude Code（作品フォルダで実行）
claude mcp add komagumi -- npx -y komagumi@latest mcp

# Codex
codex mcp add komagumi -- npx -y komagumi@latest mcp

# Antigravity（作品フォルダのパスを指定）
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-manga mcp
```

Claude CodeとCodexでは、開いたフォルダの中だけを操作します。別のフォルダを使うときは、`mcp` の前に `-p <作品フォルダ>` を付けます。Antigravityでは必ず `-p` を指定してください。空のフォルダで始めて「新しい作品を作って」と頼むこともできます。

## コマンドとして使う

```sh
npm install -g komagumi
komagumi new my-manga        # 新しい作品フォルダを作成
komagumi -p my-manga render  # 全ページを out/ に画像として書き出し
komagumi --help
```

使い方は[マニュアル](https://github.com/musenq/komagumi/blob/main/docs/manual.md)、不具合の報告は[Issues](https://github.com/musenq/komagumi/issues)へどうぞ。

## ライセンス

MITとApache-2.0のデュアルライセンスです。内蔵フォントはSIL Open Font License 1.1です。使用しているライブラリのライセンスは、OS別のパッケージ（`@musenq/komagumi-win32-x64` など）の `licenses/` にあります。
