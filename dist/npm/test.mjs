// 作ったパッケージを、利用者と同じように npx で入れて動かす。公開する前に、OSごとに確かめる。
// npmの代わりになる小さなサーバーをこのPCの中だけで動かすので、公開していなくても試せる。
//
// 使い方: node dist/npm/test.mjs <*.tgz のフォルダ> <版>
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { gunzipSync } from "node:zlib";

const [folder, version] = [path.resolve(process.argv[2]), process.argv[3]];
const check = (ok, what) => {
  if (!ok) throw new Error(what);
  console.log(`確認: ${what}`);
};

/** tgz の中の package.json */
function manifest(data) {
  const tar = gunzipSync(data);
  for (let at = 0; at < tar.length; ) {
    const name = tar.toString("utf8", at, at + 100).replace(/\0.*$/s, "");
    const size = parseInt(tar.toString("utf8", at + 124, at + 136), 8) || 0;
    if (name === "package/package.json") return JSON.parse(tar.toString("utf8", at + 512, at + 512 + size));
    at += 512 + Math.ceil(size / 512) * 512;
  }
  throw new Error("package.json がない");
}

const packages = new Map();
for (const file of readdirSync(folder).filter((f) => f.endsWith(".tgz"))) {
  const data = readFileSync(path.join(folder, file));
  packages.set(manifest(data).name, { file, data, json: manifest(data) });
}
const registry = createServer((request, response) => {
  const name = decodeURIComponent(request.url.slice(1));
  const tgz = [...packages.values()].find((p) => p.file === name);
  const found = packages.get(name);
  if (tgz) return response.end(tgz.data);
  if (!found) return response.writeHead(404).end("{}");
  const { file, data, json } = found;
  const integrity = `sha512-${createHash("sha512").update(data).digest("base64")}`;
  const dist = { tarball: `${url}/${file}`, integrity };
  response.setHeader("content-type", "application/json");
  response.end(JSON.stringify({ name, "dist-tags": { latest: json.version }, versions: { [json.version]: { ...json, dist } } }));
});
await new Promise((done) => registry.listen(0, "127.0.0.1", done));
const url = `http://127.0.0.1:${registry.address().port}`;

const temp = mkdtempSync(path.join(tmpdir(), "komagumi-npm-"));
const work = path.join(temp, "作品 その1");
mkdirSync(work);
const env = { ...process.env, npm_config_registry: url, npm_config_cache: path.join(temp, "cache"), npm_config_update_notifier: "false" };
/** npx で動かす。Windowsの npx は .cmd なので、cmd を通す */
function npx(...args) {
  const line = ["npx", "-y", `komagumi@${version}`, ...args];
  const [program, ...rest] = process.platform === "win32" ? ["cmd", "/c", ...line] : line;
  return spawn(program, rest, { cwd: work, env, stdio: ["pipe", "pipe", "inherit"] });
}
async function run(...args) {
  const child = npx(...args);
  child.stdin.end();
  let out = "";
  child.stdout.setEncoding("utf8").on("data", (d) => (out += d));
  const code = await new Promise((done) => child.on("close", done));
  return { code, out };
}

const late = setTimeout(() => {
  console.error("終わらないので、やめます");
  process.exit(1);
}, 180_000);
try {
  check((await run("--version")).out.trim() === `komagumi ${version}`, "版が合っている");
  check((await run("check")).code !== 0, "失敗したときの終了コードが伝わる");

  // -p を省くと、開いているフォルダを使う
  const server = npx("mcp");
  const closed = new Promise((done) => server.on("close", done));
  const lines = createInterface({ input: server.stdout })[Symbol.asyncIterator]();
  let id = 0;
  const send = (message) => server.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
  const ask = async (method, params) => {
    send({ id: ++id, method, params });
    const { value } = await lines.next();
    const answer = JSON.parse(value);
    if (answer.id !== id || answer.error || answer.result.isError) throw new Error(`${method}: ${value}`);
    return answer.result;
  };
  const clientInfo = { name: "npm-test", version: "1" };
  const { serverInfo } = await ask("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo });
  check(serverInfo.version === version, "MCPサーバーがつながる");
  send({ method: "notifications/initialized" });
  await ask("tools/call", { name: "create_project", arguments: { title: "試し" } });
  check(readdirSync(work).includes("komagumi.toml"), "MCPで、開いているフォルダに作品を作れる");
  const { content } = await ask("tools/call", { name: "render_page", arguments: { page: 1 } });
  check(content.some((c) => c.type === "image"), "MCPでページを描ける");
  server.stdin.end();
  check((await closed) === 0, "つながりを切ると、サーバーも終わる");
  check((await run("render")).code === 0 && readdirSync(path.join(work, "out")).includes("001.png"), "コマンドで書き出せる");
} finally {
  clearTimeout(late);
  registry.close();
  registry.closeAllConnections();
  rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
