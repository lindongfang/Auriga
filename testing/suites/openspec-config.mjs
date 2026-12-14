import {parse, YAMLParseError} from 'yaml';

const isMapping = value => value !== null && typeof value === 'object' && !Array.isArray(value);

// OpenSpec 会跳过类型不符的指引。只检查文字列表，其他配置可以合法地包含对象。
export function configErrors(source) {
  let config;
  try {
    config = parse(source, {logLevel: 'error'});
  } catch (error) {
    if (!(error instanceof YAMLParseError)) throw error;
    const position = error.linePos?.[0];
    const location = position ? `第 ${position.line} 行第 ${position.col} 列` : '';
    return [`YAML 解析失败 ${location} (${error.code})`];
  }
  if (!isMapping(config)) return ['配置根节点必须是映射'];

  const errors = [];
  function checkList(key, value) {
    if (!Array.isArray(value) || value.some(item => typeof item !== 'string')) {
      errors.push(`${key} 必须是字符串列表，含 ": " 的文字请使用引号或块文本`);
    }
  }
  for (const section of ['rules', 'operations']) {
    if (config[section] === undefined) continue;
    if (!isMapping(config[section])) {
      errors.push(`${section} 必须是映射`);
      continue;
    }
    for (const [name, value] of Object.entries(config[section])) {
      const key = `${section}.${name}`;
      if (section === 'rules') checkList(key, value);
      else if (!isMapping(value)) errors.push(`${key} 必须是映射`);
      else if (value.guidance !== undefined) checkList(`${key}.guidance`, value.guidance);
    }
  }
  return errors;
}
