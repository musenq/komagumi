#!/usr/bin/env node
// OSに合う本体（@musenq/komagumi-win32-x64 など）を探して、そのまま動かす
"use strict";

const { spawn } = require("node:child_process");
const path = require("node:path");

const PACKAGES = {
  "win32 x64": ["@musenq/komagumi-win32-x64", "komagumi.exe"],
  "darwin arm64": ["@musenq/komagumi-darwin", "komagumi"],
  "darwin x64": ["@musenq/komagumi-darwin", "komagumi"],
  "linux x64": ["@musenq/komagumi-linux-x64", "komagumi"],
};

function stop(message) {
  console.error(message);
  process.exit(1);
}

const found = PACKAGES[`${process.platform} ${process.arch}`];
if (!found) {
  stop(
    `komagumi は、このPC（${process.platform} ${process.arch}）向けには配布していません。` +
      "対応しているのは Windows x64、macOS、Linux x64 です。ソースからのビルド方法: https://github.com/musenq/komagumi",
  );
}
const [name, file] = found;

let program;
try {
  program = path.join(path.dirname(require.resolve(`${name}/package.json`)), file);
} catch {
  stop(
    `komagumi の本体（${name}）が入っていません。--omit=optional や --no-optional を付けずに、入れ直してください: npm install -g komagumi`,
  );
}

// MCPは標準入出力で通信するので、何も挟まずに渡す
const child = spawn(program, process.argv.slice(2), { stdio: "inherit" });
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(signal, () => child.kill(signal));
}
child.on("error", (e) => stop(`komagumi を起動できません（${program}）: ${e.message}`));
child.on("exit", (code) => process.exit(code ?? 1));
