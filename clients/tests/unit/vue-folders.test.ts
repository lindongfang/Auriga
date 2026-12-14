import { expect, it } from "vitest";
import { ContractCommandError } from "@auriga/contract-client";
import { folderMessage } from "../../apps/desktop-workbench/vue/backend/api/folders";
import { breadcrumbs, createdChild, folderError, matchesFolder } from "../../apps/desktop-workbench/vue/shared/folders";

it("VFLD-001 路径逐级保留宿主分隔符", () => {
  for (const expected of [
    ["C:\\", "C:\\work", "C:\\work\\app"], ["D:/", "D:/work"],
    ["\\\\server\\share", "\\\\server\\share\\work"], ["/", "/home", "/home/dev", "/home/dev/app"],
    ["/", "/a\\b", "/a\\b/end "],
  ]) expect(breadcrumbs(expected.at(-1)!).map(b => b.path)).toEqual(expected);
  expect(matchesFolder("MyApp", " APP ")).toBe(true);
  expect(matchesFolder("MyApp", "git")).toBe(false);
});

it("VFLD-002 单段名称和 UTF-8 字节上限", () => {
  for (const name of ["", "  ", ".", "..", "a/b", "a\\b", "\x01", "\x7f", "\x9f", "a:", "b*", "a.", "a ",
    "CON", "PRN.txt", "Aux", "nul", "com1.log", "LPT9", "中".repeat(86)]) expect(folderError(name)).toBeTruthy();
  for (const name of ["中".repeat(85), "my app", ".git", "COM10", " A"]) expect(folderError(name)).toBe("");
  expect(createdChild("C:\\", "app", "C:\\app")).toBe(true);
  expect(createdChild("/home", "app", "/other/app")).toBe(false);
  expect(createdChild("/", "app", "/app")).toBe(true);
});

it("VFLD-002 只展示已知错误", () => {
  const error = (text: string) => new ContractCommandError("invalid_request", "1", "host_create_directory", text);
  expect(folderMessage(error("当前目录下已存在同名文件或文件夹"), true)).toContain("同名");
  expect(folderMessage(error("宿主机父目录无写入权限，无法创建文件夹"), true)).toContain("无写入权限");
  expect(folderMessage(error("marker"), true)).not.toContain("marker");
  expect(folderMessage(Error("marker"), false)).not.toContain("marker");
});
