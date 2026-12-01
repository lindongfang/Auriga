/**
 * Rust 契约真源（`crates/contract`）与前端契约（`@app/contract-client`）一致性门禁。
 *
 * 在 Milestone 2 接入 `specta` 自动类型导出之前，双端各自声明同名常量、枚举与核心协议结构；
 * 本测试从源码文本解析两侧定义并逐项比对，防止单侧修改造成跨端协议漂移。
 */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";

import { CLIENTS_ROOT } from "./support/source-scan.mjs";

const RUST_CONTRACT = join(CLIENTS_ROOT, "..", "crates", "contract", "src", "lib.rs");
const TS_CONTRACT = join(CLIENTS_ROOT, "packages", "contract-client", "src", "index.ts");

/** 双端必须同时声明的共享字符串常量。 */
const REQUIRED_SHARED_CONSTANTS = ["BLOB_URI_SCHEME", "BLOB_HTTP_PREFIX"];

/** 双端必须同时声明的共享枚举（Rust `enum` ↔ TS 字符串字面量联合类型）。 */
const REQUIRED_SHARED_ENUMS = [
  "PrimitiveKind",
  "AccessScope",
  "ClientKind",
  "DeltaMergeMode",
  "CommandDurability",
  "AttentionUrgency",
  "ContractErrorCategory",
];

/** 双端必须同时声明且字段集合（camelCase 对齐后）一致的核心协议结构。 */
const REQUIRED_SHARED_STRUCTS = [
  "HelloFrame",
  "TimelineEventStamp",
  "StreamLaggedNotice",
  "AttentionDigestEnvelope",
];

/** 去除 Rust 行注释（含文档注释）与属性，仅用于解析常量、枚举和结构体声明。 */
function stripRustNoise(source) {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/^\s*\/\/.*$/gm, "")
    .replace(/#\[[^\]]*\]/g, "");
}

/** 解析 Rust `pub const NAME: &str = "value";`。 */
export function parseRustStringConstants(source) {
  const map = new Map();
  for (const m of stripRustNoise(source).matchAll(/pub\s+const\s+([A-Z][A-Z0-9_]*)\s*:\s*&(?:'static\s+)?str\s*=\s*"([^"]*)"\s*;/g)) {
    map.set(m[1], m[2]);
  }
  return map;
}

/** 解析 Rust 无字段枚举 `pub enum Name { A, B }`，变体名转换为 snake_case 线上表示。 */
export function parseRustUnitEnums(source) {
  const map = new Map();
  for (const m of stripRustNoise(source).matchAll(/pub\s+enum\s+([A-Z]\w*)\s*\{([^}]*)\}/g)) {
    const variants = m[2]
      .split(",")
      .map((v) => v.trim())
      .filter(Boolean);
    if (variants.every((v) => /^[A-Z]\w*$/.test(v))) {
      map.set(m[1], variants.map(toSnakeCase));
    }
  }
  return map;
}

/** 解析 Rust `pub struct Name { field_a: T, ... }`，字段名转换为 camelCase 线上表示。 */
export function parseRustStructFields(source) {
  const map = new Map();
  for (const m of stripRustNoise(source).matchAll(/pub\s+struct\s+([A-Z]\w*)\s*\{([^}]*)\}/g)) {
    const fields = [...m[2].matchAll(/(?:pub(?:\([^)]*\))?\s+)?([a-z][a-z0-9_]*)\s*:/g)].map((f) =>
      snakeToCamelCase(f[1]),
    );
    if (fields.length > 0) {
      map.set(m[1], fields);
    }
  }
  return map;
}

/** 解析 TS `export const NAME = "value" as const;`。 */
export function parseTsStringConstants(source) {
  const map = new Map();
  for (const m of source.matchAll(/export\s+const\s+([A-Z][A-Z0-9_]*)\s*(?::\s*string\s*)?=\s*"([^"]*)"(?:\s+as\s+const)?\s*;/g)) {
    map.set(m[1], m[2]);
  }
  return map;
}

/** 解析 TS `export type Name = "a" | "b";` 字符串字面量联合类型（支持单行与多行）。 */
export function parseTsLiteralUnions(source) {
  const map = new Map();
  for (const m of source.matchAll(/export\s+type\s+([A-Z]\w*)\s*=\s*((?:\s*\|?\s*"[^"]*")+)\s*;/g)) {
    map.set(m[1], [...m[2].matchAll(/"([^"]*)"/g)].map((x) => x[1]));
  }
  return map;
}

/** 解析 TS `export interface Name { readonly fieldA: T; ... }` 的字段名列表。 */
export function parseTsInterfaceFields(source) {
  const map = new Map();
  const clean = source.replace(/\/\*[\s\S]*?\*\//g, "").replace(/^\s*\/\/.*$/gm, "");
  for (const m of clean.matchAll(/export\s+interface\s+([A-Z]\w*)(?:<[^>]*>)?\s*\{([^}]*)\}/g)) {
    const fields = [...m[2].matchAll(/(?:readonly\s+)?([a-zA-Z]\w*)\??\s*:/g)].map((f) => f[1]);
    if (fields.length > 0) {
      map.set(m[1], fields);
    }
  }
  return map;
}

/** `CursorStream` → `cursor_stream`（与 serde `rename_all = "snake_case"` 一致）。 */
export function toSnakeCase(name) {
  return name.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase();
}

/** `event_seq` → `eventSeq`（与 serde `rename_all = "camelCase"` 一致）。 */
export function snakeToCamelCase(name) {
  return name.replace(/_([a-z0-9])/g, (_, ch) => ch.toUpperCase());
}

const rustSource = readFileSync(RUST_CONTRACT, "utf8");
const tsSource = readFileSync(TS_CONTRACT, "utf8");

test("解析器自检：常量、枚举、字面量联合与结构体字段", () => {
  assert.deepEqual([...parseRustStringConstants('/// 注释\npub const A_B: &str = "x";').entries()], [["A_B", "x"]]);
  assert.deepEqual(
    [...parseRustUnitEnums("pub enum K {\n    /// 文档\n    Command,\n    CursorStream,\n}").entries()],
    [["K", ["command", "cursor_stream"]]],
  );
  assert.deepEqual(
    [...parseRustStructFields("pub struct S {\n    event_seq: u64,\n    pub anchor_seq: u64,\n}").entries()],
    [["S", ["eventSeq", "anchorSeq"]]],
  );
  assert.deepEqual([...parseTsStringConstants('export const A_B = "x" as const;').entries()], [["A_B", "x"]]);
  assert.deepEqual([...parseTsLiteralUnions('export type K = "a" | "b_c";').entries()], [["K", ["a", "b_c"]]]);
  assert.deepEqual(
    [...parseTsInterfaceFields("export interface S {\n  readonly eventSeq: number;\n  anchorSeq?: number;\n}").entries()],
    [["S", ["eventSeq", "anchorSeq"]]],
  );
});

test("双端共享字符串常量同名同值", () => {
  const rust = parseRustStringConstants(rustSource);
  const ts = parseTsStringConstants(tsSource);
  for (const name of REQUIRED_SHARED_CONSTANTS) {
    assert.ok(rust.has(name), `Rust 契约缺少常量 ${name}`);
    assert.ok(ts.has(name), `TS 契约缺少常量 ${name}`);
  }
  for (const [name, value] of ts) {
    if (rust.has(name)) assert.equal(value, rust.get(name), `常量 ${name} 双端取值不一致`);
  }
});

test("双端同名枚举的线上取值集合一致", () => {
  const rust = parseRustUnitEnums(rustSource);
  const ts = parseTsLiteralUnions(tsSource);
  for (const name of REQUIRED_SHARED_ENUMS) {
    assert.ok(rust.has(name), `Rust 契约缺少枚举 ${name}`);
    assert.ok(ts.has(name), `TS 契约缺少联合类型 ${name}`);
  }
  for (const [name, literals] of ts) {
    if (!rust.has(name)) continue;
    assert.deepEqual([...literals].sort(), [...rust.get(name)].sort(), `枚举 ${name} 双端取值不一致`);
  }
});

test("双端核心协议结构的线上字段一致且流帧绑定定序戳与合并语义", () => {
  const rustStructs = parseRustStructFields(rustSource);
  const tsInterfaces = parseTsInterfaceFields(tsSource);
  for (const name of REQUIRED_SHARED_STRUCTS) {
    assert.ok(rustStructs.has(name), `Rust 契约缺少结构体 ${name}`);
    assert.ok(tsInterfaces.has(name), `TS 契约缺少接口 ${name}`);
    assert.deepEqual(
      [...tsInterfaces.get(name)].sort(),
      [...rustStructs.get(name)].sort(),
      `结构体 ${name} 双端字段不一致`,
    );
  }
  const streamFrameFields = tsInterfaces.get("CursorStreamFrame") ?? [];
  assert.ok(
    streamFrameFields.includes("stamp") && streamFrameFields.includes("mergeMode"),
    "CursorStreamFrame 必须携带统一的 TimelineEventStamp 字段 stamp 与合并语义字段 mergeMode",
  );
});
