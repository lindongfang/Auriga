import { describe, expect, it } from "vitest";
import { buildPlatformBlobUrl } from "../../apps/desktop-workbench/src/workbench/platform-port.js";
import { createDesktopHello } from "../../apps/desktop-workbench/src/workbench/shell.js";

describe("desktop-workbench smoke helpers", () => {
  it("constructs platform-specific auriga-blob URLs", () => {
    expect(buildPlatformBlobUrl("tauri-windows", "ab1234567890cdef")).toBe(
      "http://auriga-blob.localhost/ab1234567890cdef",
    );
    expect(buildPlatformBlobUrl("tauri-macos", "ab1234567890cdef")).toBe(
      "auriga-blob://localhost/ab1234567890cdef",
    );
    expect(buildPlatformBlobUrl("tauri-linux", "ab1234567890cdef")).toBe(
      "auriga-blob://localhost/ab1234567890cdef",
    );
  });

  it("creates local_workbench HelloFrame aligned with protocol", () => {
    const hello = createDesktopHello("0.1.0");
    expect(hello.clientKind).toBe("local_workbench");
    expect(hello.protocolVersion).toBeGreaterThan(0);
  });
});
