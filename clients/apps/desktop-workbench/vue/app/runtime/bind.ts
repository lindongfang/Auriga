import { createWindowBackend } from "../../backend";
import type { useSessions } from "../../models/sessions";
import type { Subscribe } from "../../shared/entry";

export function bindWindow(subscribe: Subscribe, sessions: ReturnType<typeof useSessions>) {
  const backend = createWindowBackend(subscribe);
  backend.listen(sessions.append);
  return backend.dispose;
}
