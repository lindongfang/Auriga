import { expect, it } from "vitest";
import { messageReferences } from "../../apps/desktop-workbench/vue/shared/messageReferences";

it("VREF-001 仅识别前缀并规范化行号", () => {
  expect(messageReferences("[引用工作区文件: @src/a.ts:L8-L3, @src/a.ts:L3-L8]\r\n\r\nq"))
    .toEqual(["src/a.ts:L3-L8"]);
  expect(messageReferences("@src/b.ts @src/a.ts:L4\nbody @other.ts")).toEqual(["src/b.ts", "src/a.ts:L4"]);
  expect(messageReferences("@./a\\test.ts:2-1 @@scope/a.ts")).toEqual(["a/test.ts:L1-L2", "@scope/a.ts"]);
  expect(messageReferences("@src/old:L3")).toEqual(["src/old:L3"]);
  expect(messageReferences("[引用工作区文件: @README]")).toEqual(["README"]);
});

it.each(["@alice", "hi @a.ts", "@../a.ts", "@src/../a.ts", "@/abs.ts", "@C:/x", "@C:1",
  "@a.ts:L0", "@a.ts:L3-L0", "@a.ts:L9007199254740992", "@a.ts:bad", "@https://site",
  "@a\u0000.ts", "@a\u202e.ts", "@a@b.com", "@file:foo.ts", "@old:a.ts:L2", "@old:L3", "@./OLD:L3", "@src//b.ts",
  "[引用工作区文件: @a.ts, @../no]", "@src/" + "a".repeat(4100), "@a.ts ".repeat(32) + "@b.ts ".repeat(800),
])("VREF-001 不解析不安全或有歧义的前缀 %#", value => {
  expect(messageReferences(value)).toEqual([]);
});
