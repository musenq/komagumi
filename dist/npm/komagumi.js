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

/** 画面の言葉は本体が決めるので、本体を動かせないここでは両方を出す */
function stop(english, japanese) {
  console.error(`${english}\n\n${japanese}`);
  process.exit(1);
}

const found = PACKAGES[`${process.platform} ${process.arch}`];
if (!found) {
  stop(
    `komagumi is not available for this PC (${process.platform} ${process.arch}). ` +
      "It runs on Windows x64, macOS, and Linux x64. To build it from source, see https://github.com/musenq/komagumi",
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
    `The komagumi program (${name}) is not installed. Install it again without --omit=optional or --no-optional: npm install -g komagumi`,
    `komagumi の本体（${name}）が入っていません。--omit=optional や --no-optional を付けずに、入れ直してください: npm install -g komagumi`,
  );
}

// MCPは標準入出力で通信するので、何も挟まずに渡す
const child = spawn(program, process.argv.slice(2), { stdio: "inherit" });
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(signal, () => child.kill(signal));
}
child.on("error", (e) => stop(`Could not start komagumi (${program}): ${e.message}`, `komagumi を起動できません（${program}）`));
child.on("exit", (code) => process.exit(code ?? 1));
