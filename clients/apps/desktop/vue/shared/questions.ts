export interface Choice {
  id: string;
  recommended: boolean;
}

interface Question {
  id: string;
  multiSelect: boolean;
  options: readonly Choice[];
}

interface Form {
  questions: readonly Question[];
  allowCustomInput: boolean;
}

export function distinct(ids: string[]) {
  return ids.length > 0 && ids.every(id => typeof id === "string" && id.trim()) && new Set(ids).size === ids.length;
}

export function validForm(card: Form) {
  return Array.isArray(card.questions) && distinct(card.questions.map(q => q.id)) &&
    card.questions.every(q => Array.isArray(q.options) && typeof q.multiSelect === "boolean" &&
      (q.options.length ? distinct(q.options.map((o: Choice) => o.id)) : card.allowCustomInput === true));
}

export function defaults(card: Form) {
  return card.questions.map(q => {
    const selected = q.options.filter(o => o.recommended === true).map(o => o.id);
    return q.multiSelect ? selected : selected.slice(0, 1);
  });
}

export function answer(card: Form, choices: readonly string[][], note: string) {
  const customNote = card.allowCustomInput === true ? note.trim() || null : null;
  if (customNote && new TextEncoder().encode(customNote).length > 16384) return;
  if (choices.length !== card.questions.length || !validForm(card)) return;
  const answers = [];
  for (const [i, q] of card.questions.entries()) {
    const ids = choices[i];
    if (!ids || (!ids.length && !customNote) || (!q.multiSelect && ids.length > 1) ||
        (ids.length && !distinct(ids)) || ids.some(id => !q.options.some(option => option.id === id))) return;
    answers.push({ questionId: q.id, selectedOptionIds: [...ids] });
  }
  return { kind: "submit" as const, answers, customNote };
}
