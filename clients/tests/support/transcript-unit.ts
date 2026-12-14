import { FrameSessionTransport } from "@auriga/contract-client";
import { transcriptFrames } from "../transcript-frames";

export function createMockWorkbenchTransport() {
  const host = transcriptFrames();
  const createTransport = () => new FrameSessionTransport(host.channel);
  return { host: Object.assign(host, { createTransport }), transport: createTransport() };
}
