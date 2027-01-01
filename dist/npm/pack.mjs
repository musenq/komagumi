// Releasesで配布しているファイルから、npmのパッケージを作る。
// 本体はビルドし直さず、配布済みのものをそのまま入れる。
//
// 使い方: node dist/npm/pack.mjs <配布ファイルのフォルダ> <版>
// できるもの: target/npm/*.tgz（OS別の本体が3つと、それを選んで動かす komagumi）
// 実行できる印が消えないよう、LinuxかmacOSで動かす。zipを開くのに python3 を使う
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, cpSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

const [files, version] = [path.resolve(process.argv[2]), process.argv[3]];
const root = path.resolve(import.meta.dirname, "../..");
const out = path.join(root, "target/npm");
const run = (program, ...args) => execFileSync(program, args, { cwd: out, stdio: "inherit" });
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

function pack(name, description, rest) {
  const json = {
    name,
    version,
    description,
    license: "(MIT OR Apache-2.0) AND OFL-1.1",
    homepage: "https://github.com/musenq/komagumi",
    bugs: "https://github.com/musenq/komagumi/issues",
    // 公開元のリポジトリと同じでないと、GitHubから公開できない
    repository: { type: "git", url: "git+https://github.com/musenq/komagumi.git" },
    ...rest,
  };
  writeFileSync(path.join(out, name, "package.json"), `${JSON.stringify(json, null, 2)}\n`);
  run("npm", "pack", "--silent", `./${name}`);
}

// 名前を @musenq/ に置くのは、komagumi-win32-x64 のような名前だと、npmの迷惑対策に断られるため
const platforms = [
  { name: "@musenq/komagumi-win32-x64", file: `komagumi-${version}-windows-x64.zip`, os: "win32", cpu: ["x64"] },
  { name: "@musenq/komagumi-darwin", file: `komagumi-${version}-macos.tar.gz`, os: "darwin", cpu: ["arm64", "x64"] },
  { name: "@musenq/komagumi-linux-x64", file: `komagumi-${version}-linux-x64.tar.gz`, os: "linux", cpu: ["x64"] },
];
for (const { name, file, os, cpu } of platforms) {
  const [dir, from] = [path.join(out, name), path.join(out, `from-${os}`)];
  const exe = os === "win32" ? "komagumi.exe" : "komagumi";
  mkdirSync(dir, { recursive: true });
  mkdirSync(from);
  if (file.endsWith(".zip")) run("python3", "-I", "-m", "zipfile", "-e", path.join(files, file), from);
  else run("tar", "-xzf", path.join(files, file), "-C", from, "--strip-components=1");
  copyFileSync(path.join(from, exe), path.join(dir, exe));
  chmodSync(path.join(dir, exe), 0o755);
  cpSync(path.join(from, "licenses"), path.join(dir, "licenses"), { recursive: true });
  rmSync(from, { recursive: true });
  const about = `The komagumi program for ${os} / komagumi の本体（${os}）`;
  writeFileSync(
    path.join(dir, "README.md"),
    `The [komagumi](https://www.npmjs.com/package/komagumi) program for ${os}. Install \`komagumi\` instead of this package.\n\n` +
      `[komagumi](https://www.npmjs.com/package/komagumi) の本体（${os}）です。直接は入れず、\`komagumi\` を入れてください。\n`,
  );
  pack(name, about, { os: [os], cpu, files: [exe, "licenses"], preferUnplugged: true, publishConfig: { access: "public" } });
}

mkdirSync(path.join(out, "komagumi"));
for (const file of ["dist/npm/komagumi.js", "dist/npm/README.md", "LICENSE-MIT", "LICENSE-APACHE"]) {
  copyFileSync(path.join(root, file), path.join(out, "komagumi", path.basename(file)));
}
pack("komagumi", "Comic and manga typesetting tool for humans and AI (CLI and MCP server) / AIと人が同じ原稿を扱えるマンガ組版ツール", {
  keywords: ["manga", "comic", "typesetting", "mcp", "mcp-server"],
  bin: { komagumi: "komagumi.js" },
  files: ["komagumi.js", "LICENSE-MIT", "LICENSE-APACHE"],
  engines: { node: ">=18" },
  optionalDependencies: Object.fromEntries(platforms.map((p) => [p.name, version])),
});
