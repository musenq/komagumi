# komagumi

AIと人が同じ原稿ファイルを扱えるマンガ組版ツールです。イラストとセリフを用意すれば、コマ割り・フキダシ配置・縦書き写植からPDF・EPUB・PSDの書き出しまでをコマンドやAIから行えます。

![見本ページ](https://raw.githubusercontent.com/musenq/komagumi/main/examples/sample/preview.png)

このパッケージには `komagumi` コマンドとMCPサーバーが含まれます（対応OS：Windows x64・macOS・Linux x64）。マウス操作で編集できるGUIエディタは、[GitHub Releases](https://github.com/musenq/komagumi/releases)からダウンロードできます。

## AIクライアントから使う

お使いのクライアントに合わせて、次のコマンドを実行してください。

```sh
# Claude Code（作品フォルダで実行）
claude mcp add komagumi -- npx -y komagumi@latest mcp

# Codex
codex mcp add komagumi -- npx -y komagumi@latest mcp

# Antigravity（作品フォルダのパスを指定）
agy mcp add komagumi -- npx -y komagumi@latest -p /path/to/my-manga mcp
```

Claude CodeとCodexでは開いているフォルダが対象になります。別のフォルダを指定したい場合は `mcp` の前に `-p <作品フォルダ>` を付けてください（Antigravityでは `-p` の指定が必須です）。空のフォルダで始めて、AIに「新しい作品を作って」と依頼することもできます。

## コマンドとして使う

```sh
npm install -g komagumi
komagumi new my-manga        # 新しい作品フォルダを作成
komagumi -p my-manga render  # 全ページを out/ に画像として書き出し
komagumi --help
```

詳しい使い方は[マニュアル](https://github.com/musenq/komagumi/blob/main/docs/manual.md)をご覧ください。不具合の報告は[Issues](https://github.com/musenq/komagumi/issues)で受け付けています。

## ライセンス

MITとApache-2.0のデュアルライセンスです。内蔵フォントはSIL Open Font License 1.1です。依存ライブラリのライセンス表記は、各OS向けパッケージ（`@musenq/komagumi-win32-x64` など）の `licenses/` に収録しています。
