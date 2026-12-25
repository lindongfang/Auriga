export type OptionScope = "session" | "turn";
export type OptionValues = Record<string, string>;

interface OptionLabel {
  readonly label: string;
  readonly description?: string | null;
}

export interface NativeOption extends OptionLabel {
  readonly key: string;
  readonly scope: OptionScope | "unknown";
  readonly choices: readonly (OptionLabel & { readonly value: string })[];
  readonly defaultValue?: string | null;
}

type Descriptors = readonly NativeOption[] | undefined;
const utf8 = new TextEncoder();

// 与运行库 effective::safe_key 一致，带命名空间的键也不能绕过保留项。
const reserved = [
  "model", "permissionmode", "effort", "args", "argv", "env", "environment",
  "credential", "credentials", "password", "apikey", "prompt", "instructions", "token", "secret",
];

function validKey(key: string) {
  if (typeof key !== "string" || !key || key.length > 64 || /[^a-zA-Z0-9_./-]/u.test(key)) return false;
  const normalized = key.replace(/[_./-]/g, "").toLowerCase();
  return !reserved.some(suffix => normalized.endsWith(suffix));
}

export function optionText(raw: string | undefined): string | undefined {
  if (typeof raw !== "string" || /[\p{Cc}\p{Cs}]/u.test(raw)) return;
  // Rust str::trim 使用 Unicode White_Space，不会像 JS trim 一样移除 U+FEFF。
  let start = 0;
  let end = raw.length;
  while (start < end && /\p{White_Space}/u.test(raw.charAt(start))) start++;
  while (end > start && /\p{White_Space}/u.test(raw.charAt(end - 1))) end--;
  if (end === start || end - start > 512) return;
  const value = raw.slice(start, end);
  if (utf8.encode(value).length <= 512) return value;
}

function validLabel(item: OptionLabel) {
  return typeof item.label === "string" && !!item.label.trim() && !/[\p{Cc}\p{Cs}]/u.test(item.label)
    && (item.description == null || typeof item.description === "string");
}

function validDeclaration(option: NativeOption) {
  if (!validLabel(option) || !Array.isArray(option.choices)) return false;
  const values = new Set<string>();
  for (const choice of option.choices) {
    if (!choice || !validLabel(choice) || typeof choice.value !== "string"
      || optionText(choice.value) !== choice.value || values.has(choice.value)) return false;
    values.add(choice.value);
  }
  const value = option.defaultValue;
  return value == null || (optionText(value) === value && (!values.size || values.has(value)));
}

function inspect(descriptors: Descriptors, scope: OptionScope) {
  const available = new Map<string, NativeOption>();
  const first = new Map<string, NativeOption>();
  let malformed = descriptors !== undefined && !Array.isArray(descriptors);
  const items = malformed ? [] : descriptors ?? [];
  let unknownScope = false;
  let repeated = false;
  for (const option of items) {
    if (!option || !validKey(option.key)) {
      malformed = true;
      continue;
    }
    // 节点先按键取首项，再判断作用域。即使首项不能使用也不可回退到后项。
    const previous = first.get(option.key);
    if (!previous) first.set(option.key, option);
    else if (previous.scope === scope || option.scope === scope) repeated = true;
    if (option.scope !== "session" && option.scope !== "turn") unknownScope = true;
    else if (!validDeclaration(option)) malformed = true;
    else if (!previous && option.scope === scope) available.set(option.key, option);
  }
  const issue = [
    unknownScope && "部分扩展选项的作用域未知，无法使用。",
    malformed && "部分扩展选项声明无效，无法使用。",
    repeated && "扩展选项重复声明，仅以首项为准。",
  ].filter(Boolean).join(" ");
  return { available, issue };
}

export function hasOptions(descriptors: Descriptors, scope: OptionScope) {
  if (descriptors === undefined) return false;
  const { available, issue } = inspect(descriptors, scope);
  return !!available.size || !!issue;
}

export function scopedOptions(descriptors: Descriptors, scope: OptionScope): readonly NativeOption[] {
  return Array.from(inspect(descriptors, scope).available.values());
}

export function optionIssue(descriptors: Descriptors, scope: OptionScope): string {
  return inspect(descriptors, scope).issue;
}

function accepts(option: NativeOption, value: string) {
  return !option.choices.length || option.choices.some(choice => choice.value === value);
}

export function validOptionValue(option: NativeOption, value: string | undefined): boolean {
  const normalized = optionText(value);
  return normalized !== undefined && (option.scope === "session" || option.scope === "turn")
    && validKey(option.key) && validDeclaration(option) && accepts(option, normalized);
}

function sameMeaning(original: NativeOption, current: NativeOption | undefined) {
  if (!current || (original.defaultValue ?? null) !== (current.defaultValue ?? null)
    || original.choices.length !== current.choices.length) return false;
  const values = new Set(original.choices.map(choice => choice.value));
  return current.choices.every(choice => values.has(choice.value));
}

export function changedOptionKeys(descriptors: Descriptors, latest: Descriptors, scope: OptionScope,
  explicit: Readonly<OptionValues>) {
  const original = inspect(descriptors, scope).available;
  const current = inspect(latest, scope).available;
  return new Set(Object.keys(explicit).filter(key => {
    const option = original.get(key);
    return !option || !sameMeaning(option, current.get(key));
  }));
}

function reject(error: string) {
  return { values: {}, error };
}

export function prepareOptions(
  descriptors: Descriptors,
  scope: OptionScope,
  explicit: Readonly<OptionValues> | undefined,
  stripDefaults: boolean,
  latest?: readonly NativeOption[],
): { values: OptionValues; error: string } {
  if (explicit !== undefined && (!explicit || typeof explicit !== "object" || Array.isArray(explicit))) {
    return reject("扩展选项格式不正确，请清除后重试。");
  }
  const entries = Object.entries(explicit ?? {});
  if (!entries.length) return { values: {}, error: "" };
  if (entries.length > 32) return reject("一次最多设置 32 项扩展选项。");
  const original = inspect(descriptors, scope).available;
  const current = latest === undefined ? undefined : inspect(latest, scope).available;
  const values = new Map<string, string>();
  for (const [key, raw] of entries) {
    const option = original.get(key);
    if (!option) return reject("扩展选项未声明或不适用于当前操作，请清除后重试。");
    if (current && !sameMeaning(option, current.get(key))) {
      return reject("扩展选项已变更，请重新选择或清除。");
    }
    const value = optionText(raw);
    if (value === undefined) return reject("请填写非空的扩展选项值，不含控制字符且不超过 512 字节。");
    if (!accepts(option, value)) return reject("扩展选项值不在可选范围内，请重新选择。");
    if (!stripDefaults || value !== option.defaultValue) values.set(key, value);
  }
  // 以数据属性创建键，避免触发 __proto__ 等继承的赋值器。
  return { values: Object.fromEntries(values), error: "" };
}
