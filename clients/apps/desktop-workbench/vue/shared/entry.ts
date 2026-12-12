export interface Entry {
  node: string;
  id: string;
  project: string;
  title: string;
  branch: string;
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
