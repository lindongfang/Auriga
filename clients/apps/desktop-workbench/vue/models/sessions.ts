import { defineStore } from "pinia";
import { keyOf, type Entry, type Update } from "../shared/entry";

export const useSessions = defineStore("sessions", {
  state: () => ({
    drafts: {} as Record<string, string>,
    messages: {} as Record<string, Update[]>,
  }),
  actions: {
    edit(entry: Entry, text: string) {
      this.drafts[keyOf(entry)] = text;
    },
    append(update: Update) {
      const key = keyOf(update);
      (this.messages[key] ??= []).push(update);
    },
  },
});
