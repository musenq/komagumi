#!/usr/bin/env bash
# 配布するファイルを作り、展開し直して動くか確かめる。
#
# 使い方: dist/package.sh <実行ファイル> <windows-x64 | macos | linux-x64> <ライセンス一覧>
# できるもの: target/dist/komagumi-<版>-<OS>.zip（Windows）か .tar.gz
set -euo pipefail

binary=$1 platform=$2 notices=$3
root=$(cd "$(dirname "$0")/.." && pwd)
version=$("$binary" --version | tr -d '\r' | cut -d' ' -f2)
name=komagumi-$version-$platform
out=$root/target/dist

rm -rf "${out:?}/$name" "$out/try"
mkdir -p "$out/$name/licenses" "$out/try"
cp "$binary" "$out/$name/"
cp "$notices" "$out/$name/licenses/THIRD-PARTY.txt"
cd "$root"
cp LICENSE-MIT LICENSE-APACHE crates/komagumi-core/fonts/OFL-*.txt "$out/$name/licenses/"
cp -R docs/manual.md docs/images "$out/$name/"
# 見本は、記録されたファイルだけを入れる（書き出した out/ は入れない）
git archive HEAD:examples/sample --prefix="$name/sample/" | tar -x -C "$out"

cd "$out"
if [[ $platform == windows-* ]]; then
  archive=$name.zip
  rm -f "$archive"
  # Windowsの「すべて展開」は、zipと同じ名前のフォルダを作る。二重にならないよう、中身だけを入れる
  (cd "$name" && 7z a -bso0 "../$archive" .)
  7z x -bso0 -o"try/$name" "$archive"
else
  archive=$name.tar.gz
  tar -czf "$archive" "$name"
  tar -xzf "$archive" -C try
fi

# 受け取った人と同じように、展開したものだけで見本を描く
cd "try/$name"
komagumi=./$(basename "$binary")
"$komagumi" -p sample check
"$komagumi" -p sample render
"$komagumi" -p sample export
"$komagumi" new my-manga
"$komagumi" -p my-manga render
test -s sample/out/001.png -a -s sample/out/book.pdf -a -s my-manga/out/001.png
echo "できました: target/dist/$archive"
