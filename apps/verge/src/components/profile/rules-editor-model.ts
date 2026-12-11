import { dump, load } from 'js-yaml'

import { readProfileFile, saveProfileFile } from '@/services/cmds'

export interface RuleSequences {
  prepend: string[]
  append: string[]
  delete: string[]
}

function readMapping(text: string): Record<string, unknown> {
  const value = load(text) ?? {}
  if (typeof value !== 'object' || Array.isArray(value)) {
    throw new Error('规则文件需要包含 prepend、append 和 delete 列表')
  }
  return value as Record<string, unknown>
}

export function parseRuleSequences(text: string): RuleSequences {
  const value = readMapping(text)
  const list = (key: keyof RuleSequences): string[] => {
    const rows = value[key]
    if (rows === undefined) return []
    if (!Array.isArray(rows) || !rows.every((row) => typeof row === 'string')) {
      throw new Error(`${key} 必须是规则文本列表`)
    }
    return rows
  }
  return {
    prepend: list('prepend'),
    append: list('append'),
    delete: list('delete'),
  }
}

export function serializeRuleSequences(
  text: string,
  sequences: RuleSequences,
): string {
  const original = readMapping(text)
  const unchanged = (Object.keys(sequences) as (keyof RuleSequences)[]).every(
    (key) => {
      const rows = original[key]
      return (
        Array.isArray(rows) &&
        rows.length === sequences[key].length &&
        rows.every((row, index) => row === sequences[key][index])
      )
    },
  )
  return unchanged
    ? text
    : dump({ ...original, ...sequences }, { forceQuotes: true })
}

export function moveRule(list: string[], from: number, to: number) {
  if (
    from < 0 ||
    from >= list.length ||
    to < 0 ||
    to >= list.length ||
    from === to
  )
    return list
  const result = [...list]
  result.splice(to, 0, ...result.splice(from, 1))
  return result
}

export function replaceRule(list: string[], index: number, raw: string) {
  const rule = raw.trim()
  if (!rule || /[\r\n]/u.test(rule) || !/^[^,]+,.+$/u.test(rule)) {
    throw new Error('请输入一行完整的 Clash 规则')
  }
  if (list.some((row, i) => i !== index && row === rule)) {
    throw new Error('该列表中已有相同规则')
  }
  return list.map((row, i) => (i === index ? rule : row))
}

export async function saveRuleEdits(
  uid: string,
  savedText: string,
  text: string,
  visual?: RuleSequences,
) {
  const next = serializeRuleSequences(text, visual ?? parseRuleSequences(text))
  if ((await readProfileFile(uid)) !== savedText) {
    throw new Error('规则文件已变更，请保留草稿并重新载入后再保存')
  }
  if (!(await saveProfileFile(uid, next))) {
    throw new Error('规则校验或应用失败，草稿已保留')
  }
  return next
}
