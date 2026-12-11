import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import path from 'node:path'

import { load } from 'js-yaml'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { readProfileFile, saveProfileFile } from '@/services/cmds'

import {
  moveRule,
  parseRuleSequences,
  replaceRule,
  saveRuleEdits,
  serializeRuleSequences,
} from '@/components/profile/rules-editor-model'

vi.mock('@/services/cmds', () => ({
  readProfileFile: vi.fn(),
  saveProfileFile: vi.fn(),
}))

describe('subscription rule edits', () => {
  const original =
    "# profile extensions\nprepend: []\nappend: ['MATCH,DIRECT']\ndelete: []\nowner: work\n"
  const uid = 'rules-for-work'
  let dir: string
  beforeEach(async () => {
    dir = await mkdtemp(path.join(tmpdir(), 'verge-rules-'))
    await writeFile(path.join(dir, uid), original)
    vi.mocked(readProfileFile).mockImplementation((id) =>
      readFile(path.join(dir, id), 'utf8'),
    )
    vi.mocked(saveProfileFile).mockImplementation(async (id, text) => {
      await writeFile(path.join(dir, id), text)
      return true
    })
  })
  afterEach(async () => {
    vi.resetAllMocks()
    await rm(dir, { recursive: true, force: true })
  })

  it('adds, edits, reorders and deletes rules in the targeted extension and reopens in that order', async () => {
    const seq = parseRuleSequences(original)
    seq.prepend = [
      'DOMAIN,a.test,DIRECT',
      'DOMAIN,b.test,DIRECT',
      'DOMAIN,c.test,DIRECT',
    ]
    seq.prepend = replaceRule(seq.prepend, 1, 'DOMAIN,b.test,REJECT')
    seq.prepend = moveRule(seq.prepend, 1, 0)
    seq.prepend.pop()
    seq.delete = ['DOMAIN,from-subscription.test,DIRECT']
    const saved = await saveRuleEdits(uid, original, original, seq)
    const reopened = await readProfileFile(uid)
    expect(reopened).toBe(saved)
    expect(parseRuleSequences(reopened)).toEqual({
      prepend: ['DOMAIN,b.test,REJECT', 'DOMAIN,a.test,DIRECT'],
      append: ['MATCH,DIRECT'],
      delete: seq.delete,
    })
    expect(load(reopened)).toHaveProperty('owner', 'work')
  })

  it('preserves unchanged YAML, order and comments in advanced mode', async () => {
    expect(serializeRuleSequences(original, parseRuleSequences(original))).toBe(
      original,
    )
    const raw = original.replace(
      'prepend: []',
      "prepend: ['DOMAIN,first.test,DIRECT', 'MATCH,REJECT']",
    )
    expect(await saveRuleEdits(uid, original, raw)).toBe(raw)
    expect(await readProfileFile(uid)).toBe(raw)
  })

  it('rejects malformed YAML, invalid rule lists and duplicate edits without writing', async () => {
    for (const invalid of [
      '[broken',
      '- not a mapping',
      'prepend: [{name: A}]',
      'delete: wrong',
    ]) {
      await expect(saveRuleEdits(uid, original, invalid)).rejects.toThrow()
    }
    const list = ['MATCH,DIRECT', 'MATCH,REJECT']
    expect(() => replaceRule(list, 0, 'MATCH,REJECT')).toThrow()
    expect(() => replaceRule(list, 0, 'incomplete')).toThrow()
    expect(moveRule(list, -1, 0)).toBe(list)
    expect(saveProfileFile).not.toHaveBeenCalled()
  })

  it('keeps an external edit, and allows retrying the same draft after a native rejection', async () => {
    const draft = { ...parseRuleSequences(original), prepend: ['MATCH,REJECT'] }
    await writeFile(path.join(dir, uid), `# changed on disk\n${original}`)
    await expect(saveRuleEdits(uid, original, original, draft)).rejects.toThrow(
      '已变更',
    )
    expect(saveProfileFile).not.toHaveBeenCalled()
    await writeFile(path.join(dir, uid), original)
    vi.mocked(saveProfileFile)
      .mockResolvedValueOnce(false)
      .mockRejectedValueOnce(new Error('read-only'))
    await expect(saveRuleEdits(uid, original, original, draft)).rejects.toThrow(
      '草稿已保留',
    )
    await expect(saveRuleEdits(uid, original, original, draft)).rejects.toThrow(
      'read-only',
    )
    expect(await readProfileFile(uid)).toBe(original)
    const saved = await saveRuleEdits(uid, original, original, draft)
    expect(parseRuleSequences(saved).prepend).toEqual(['MATCH,REJECT'])
  })
})
