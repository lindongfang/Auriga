import { it, expect } from "vitest";
import type { CommandPayload, CommandResponse } from "@auriga/contract-client";
import samples from "../../../crates/protocol/tests/fixtures/v1/wire_samples.json";

it("TSREF-001 round trips legacy, recovery and detail frames", () => {
  for (const requestId of ["req-hist-page", "req-recovery", "req-detail"]) {
    const req = samples.clientFrames.find((f) => f.requestId === requestId);
    const res = samples.serverFrames.find((f) => f.requestId === requestId);
    expect(req?.command).toBeDefined();
    expect(res?.outcome?.response).toBeDefined();
    const command: CommandPayload = JSON.parse(JSON.stringify(req?.command));
    const response: CommandResponse = JSON.parse(JSON.stringify(res?.outcome?.response));
    expect(command.action).toBe(response.action);
    expect(command).toEqual(req?.command);
    expect(response).toEqual(res?.outcome?.response);
    if (response.action === "history_detail") {
      expect(atob(response.data.dataBase64)).toEqual("abc");
      expect(response.data.nextOffset).toBe(3);
    } else if (response.action === "session_history_page") {
      expect(response.data.boundarySeq).toBe(requestId === "req-recovery" ? 5 : undefined);
    }
  }
});
