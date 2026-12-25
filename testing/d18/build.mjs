// Build a disposable observer copy from the current production web bundle, preserving the shell and CSP.
import { cpSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { basename, resolve, join, dirname } from "node:path";
import { execFileSync, spawnSync } from "node:child_process";
if (process.platform !== "win32" || !/^[a-z]:[\\/].*?[\\/]?d18[^\\/]*[\\/]target$/i.test(process.env.CARGO_TARGET_DIR || "") || process.env.TAURI_CONFIG) throw Error("Use a dedicated d18 target and unmodified shell configuration");
const target = resolve(process.env.CARGO_TARGET_DIR);
if (!/^d18/i.test(basename(dirname(target)))) throw Error("independent output directory required");
const dist = resolve("clients/apps/desktop/dist");
const dir = mkdtempSync(join(dist, "qa-d18-"));
cpSync(join(dist, "web"), dir, { recursive: true });
const index = join(dir, "index.html");
const page = readFileSync(index, "utf8");
const entry = '<script type="module"';
if (page.split(entry).length !== 2) throw Error("unexpected build configuration");
writeFileSync(index, page.replace(entry, '<script type="module" src="/qa-observer.js"></script>\n    ' + entry));
for (const file of ["qa-observer.js", "ui-observer.js"]) {
  const source = new URL("./" + file, import.meta.url);
  cpSync(source, join(dir, file));
}
const env = { ...process.env, TAURI_CONFIG: JSON.stringify({ build: { frontendDist: "../dist/" + basename(dir) } }) };
for (const [pkg, bin] of [["auriga-desktop", "auri-desktop"], ["auriga-node", "auri"]]) {
  const res = spawnSync("cargo", ["build", "--locked", "-p", pkg, "--bin", bin], { env, stdio: "inherit", windowsHide: true });
  if (res.status !== 0) process.exit(1);
}
const git = (...args) => execFileSync("git", args, { encoding: "utf8", windowsHide: true }).trim();
const hash = path => createHash("sha256").update(readFileSync(path)).digest("hex");
const stamp = {
  candidate: git("rev-parse", "HEAD"), clean: !git("status", "--porcelain"),
  assets: basename(dir), qaOnly: true, shell: hash(join(target, "debug/auri-desktop.exe")),
  cli: hash(join(target, "debug/auri.exe")), inputIndex: hash(join(dist, "web/index.html"))
};
writeFileSync(join(target, "d18-observer.json"), JSON.stringify(stamp, null, 2) + "\n");
console.log("D18 test copy", stamp);
