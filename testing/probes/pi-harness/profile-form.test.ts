import { createInitialInstallDraft, validateInstallHarnessInput } from "../../../clients/web/src/management/workspace-catalog-view";

for (const wire of ["1", "2"] as const) {
  it(`serializes the single Pi recipe for wire ${wire}`, () => {
    const draft = {
      ...createInitialInstallDraft(), harnessName: "Pi", sourceName: "Pi adapter",
      executable: "C:\\Program Files\\nodejs\\node.exe",
      argsText: '  C:\\隔离 空间\\index.js  ', wire,
    };
    const input = validateInstallHarnessInput(draft, null);
    expect(input.args).toEqual(["C:\\隔离 空间\\index.js"]);
    expect(input.recipes).toEqual([{ wire: Number(wire), mcpServers: [], additionalDirectories: [], extra: {} }]);
  });
}
