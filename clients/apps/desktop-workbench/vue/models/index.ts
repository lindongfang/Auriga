export interface Entry {
  node: string;
  id: string;
  project: string;
  title: string;
  branch: string;
  status: string;
  reference?: string;
  question: string;
  answer: string;
}

export interface Update {
  node: string;
  id: string;
  text: string;
  mine: boolean;
}

export type Subscribe = (receive: (update: Update) => void) => () => void;
export const keyOf = ({ node, id }: Pick<Entry, "node" | "id">) => JSON.stringify([node, id]);

export interface Workspace {
  folders: readonly (readonly [string, ...string[]])[];
  title: string;
  tasks: readonly { name: string; complete: boolean }[];
  agents: readonly { name: string; state: string }[];
}
export { toolDisplay } from "./tools";
export { useSessionDefaults } from "./sessionDefaults";
export { usePreferences, widths } from "./preferences";
export { useSidebar } from "./sidebar";
export { useAppearance, modes, themes } from "./appearance";
export type { Timeline, Message } from "./timeline";
