import { describe, expect, it, vi } from "vitest";
import {
  createRuleDraft,
  prepareRuleDraft,
  type RuleDraft,
  type SetRuleDraft,
  saveRuleDraft,
  subscriptionRulePage,
  updateRuleOrder,
} from "./routing-rules";

const targets = ["DIRECT", "REJECT", "备用出口"];
const saved = ["DOMAIN,old.example,DIRECT", "MATCH,备用出口"];

describe("custom rule drafts", () => {
  it("prefills a subscription rule as a new custom rule and retains complex syntax", () => {
    const sourceRule = "DOMAIN-SUFFIX,provider.example,备用出口";
    const draft = createRuleDraft(saved, targets, { sourceRule });
    expect(draft.index).toBeNull();
    if (draft.input.kind !== "domain") throw new Error("Expected domain form");
    expect(draft.input.target).toBe("备用出口");
    const edited = { ...draft, input: { ...draft.input, target: "REJECT" } };
    expect(prepareRuleDraft(edited, saved, targets).request).toEqual({
      action: "saveUserRules",
      expectedRules: saved,
      rules: ["DOMAIN-SUFFIX,provider.example,REJECT", ...saved],
    });
    const complex = "IP-CIDR6,2001:db8::/32,DIRECT,no-resolve";
    expect(
      createRuleDraft(saved, targets, { sourceRule: complex }).input,
    ).toEqual({
      kind: "clash",
      text: complex,
    });
  });

  it("prepends a domain suffix sent directly using the defaults", () => {
    const draft = createRuleDraft(saved, targets);
    expect(draft.input).toEqual({
      kind: "domain",
      type: "DOMAIN-SUFFIX",
      value: "",
      target: "DIRECT",
    });
    const result = prepareRuleDraft(
      {
        ...draft,
        input: {
          kind: "domain",
          type: "DOMAIN-SUFFIX",
          value: "  Example.NET  ",
          target: "DIRECT",
        },
      },
      saved,
      targets,
    );
    expect(result).toMatchObject({
      request: {
        action: "saveUserRules",
        rules: ["DOMAIN-SUFFIX,example.net,DIRECT", ...saved],
        expectedRules: saved,
      },
      error: null,
    });
  });

  it("allows common domain conditions and checks the target against current groups", () => {
    const draft = createRuleDraft(saved, targets);
    const exact: RuleDraft = {
      ...draft,
      input: {
        kind: "domain",
        type: "DOMAIN",
        value: "api.example.net",
        target: "备用出口",
      },
    };
    const keyword: RuleDraft = {
      ...draft,
      input: {
        kind: "domain",
        type: "DOMAIN-KEYWORD",
        value: "Api-CDN.",
        target: "REJECT",
      },
    };
    expect(prepareRuleDraft(exact, saved, targets).request?.rules[0]).toBe(
      "DOMAIN,api.example.net,备用出口",
    );
    expect(prepareRuleDraft(keyword, saved, targets).request?.rules[0]).toBe(
      "DOMAIN-KEYWORD,api-cdn.,REJECT",
    );
    expect(prepareRuleDraft(exact, saved, ["DIRECT", "REJECT"])).toMatchObject({
      request: null,
      error: expect.stringContaining("出站"),
    });
  });

  it.each([
    ["DOMAIN-SUFFIX", "*.example.net"],
    ["DOMAIN-SUFFIX", "example..net"],
    ["DOMAIN", "https://example.net"],
    ["DOMAIN", "-api.example.net"],
    ["DOMAIN", ""],
    ["DOMAIN-KEYWORD", "two words"],
    ["DOMAIN-KEYWORD", "cdn,REJECT"],
  ] as const)("rejects invalid %s input %s", (type, value) => {
    const draft = createRuleDraft(saved, targets);
    expect(
      prepareRuleDraft(
        { ...draft, input: { kind: "domain", type, value, target: "DIRECT" } },
        saved,
        targets,
      ),
    ).toMatchObject({ request: null, error: expect.any(String) });
  });

  it("prepends the pasted batch in its original order", () => {
    const draft = createRuleDraft(saved, targets, { raw: true });
    const first = "DOMAIN-REGEX,^a,,b$,REJECT";
    const second = "IP-CIDR6,2001:db8::/32,DIRECT,no-resolve";
    const result = prepareRuleDraft(
      { ...draft, input: { kind: "clash", text: `${first}\r\n\r\n${second}` } },
      saved,
      targets,
    );
    expect(result.request?.rules).toEqual([first, second, ...saved]);
  });

  it("accepts a pasted batch larger than a JavaScript argument list", () => {
    const draft = createRuleDraft(saved, targets, { raw: true });
    const line = "DOMAIN,batch.example,DIRECT";
    const count = 150_000;
    const result = prepareRuleDraft(
      {
        ...draft,
        input: { kind: "clash", text: `${line}\n`.repeat(count) },
      },
      saved,
      targets,
    );
    expect(result.request?.rules).toHaveLength(count + saved.length);
    expect(result.request?.rules.slice(count - 1)).toEqual([line, ...saved]);
  });

  it("opens a complex rule in raw mode and replaces only its position", () => {
    const legacy = "AND,((NETWORK,UDP),(DST-PORT,443)),REJECT";
    const custom = [saved[0], legacy, saved[1]];
    const draft = createRuleDraft(custom, targets, { index: 1 });
    expect(draft.input).toEqual({ kind: "clash", text: legacy });
    const updated = "IP-CIDR,192.0.2.0/24,DIRECT,no-resolve";
    expect(
      prepareRuleDraft(
        { ...draft, input: { kind: "clash", text: updated } },
        custom,
        targets,
      ).request,
    ).toMatchObject({
      rules: [saved[0], updated, saved[1]],
      expectedRules: custom,
    });
    expect(
      prepareRuleDraft(
        { ...draft, input: { kind: "clash", text: `${legacy}\n${updated}` } },
        custom,
        targets,
      ),
    ).toMatchObject({ request: null, error: expect.stringContaining("一条") });
  });

  it("blocks a stale draft while retaining its original list and text", () => {
    const draft = {
      ...createRuleDraft(saved, targets, { index: 0 }),
      input: { kind: "clash", text: "DOMAIN,new.example,REJECT" } as const,
    };
    expect(prepareRuleDraft(draft, [...saved], targets).request).not.toBeNull();
    expect(
      prepareRuleDraft(draft, [saved[1], saved[0]], targets),
    ).toMatchObject({ request: null, conflict: true });
    expect(draft.expectedRules).toEqual(saved);
    expect(draft.input.text).toBe("DOMAIN,new.example,REJECT");
  });

  it("keeps a failed save and clears that specific draft after success", async () => {
    const draft = createRuleDraft(saved, targets, { raw: true });
    draft.input = { kind: "clash", text: "DOMAIN,new.example,REJECT" };
    const { request } = prepareRuleDraft(draft, saved, targets);
    if (!request) throw new Error("Expected a valid rule update.");
    let current: RuleDraft | null = draft;
    const setDraft: SetRuleDraft = (update) => {
      current = typeof update === "function" ? update(current) : update;
    };
    const submit = vi.fn().mockResolvedValueOnce(false).mockResolvedValue(true);

    await saveRuleDraft(draft, request, submit, setDraft);
    expect(current).toBe(draft);
    expect(submit).toHaveBeenCalledWith(request);

    const anotherDraft = createRuleDraft(saved, targets);
    const success = saveRuleDraft(draft, request, submit, setDraft);
    current = anotherDraft;
    await success;
    expect(current).toBe(anotherDraft);

    current = draft;
    await saveRuleDraft(draft, request, submit, setDraft);
    expect(current).toBeNull();
  });
});

describe("custom rule actions", () => {
  it("moves and deletes by position, using the current saved order as the baseline", () => {
    const custom = [saved[0], saved[0], saved[1]];
    expect(updateRuleOrder(custom, 2, "up")).toEqual({
      action: "saveUserRules",
      expectedRules: custom,
      rules: [saved[0], saved[1], saved[0]],
    });
    expect(updateRuleOrder(custom, 0, "down")?.rules).toEqual(custom);
    expect(updateRuleOrder(custom, 1, "remove")?.rules).toEqual(saved);
    expect(updateRuleOrder([saved[0]], 0, "remove")?.rules).toEqual([]);
    expect(updateRuleOrder(custom, 0, "up")).toBeNull();
    expect(updateRuleOrder(custom, 2, "down")).toBeNull();
  });
});

describe("subscription rule pagination", () => {
  it("keeps original line numbers when searching and clamps past the end", () => {
    const originals = [
      "DOMAIN,one.example,DIRECT",
      "DOMAIN,two.example,REJECT",
      "  MATCH,DIRECT  ",
    ];
    expect(subscriptionRulePage(originals, " direct ", 9)).toEqual({
      lines: [
        { number: 1, rule: originals[0] },
        { number: 3, rule: originals[2] },
      ],
      total: 2,
      page: 0,
      pageCount: 1,
    });
  });

  it("leaves later pages available in source order", () => {
    const originals = Array.from(
      { length: 110 },
      (_, index) => `DOMAIN,entry${index}.example,DIRECT`,
    );
    const page = subscriptionRulePage(originals, "", 2);
    expect(page).toMatchObject({ total: 110, page: 2, pageCount: 3 });
    expect(page.lines).toHaveLength(10);
    expect(page.lines[0]).toEqual({ number: 101, rule: originals[100] });
    expect(page.lines[9]).toEqual({ number: 110, rule: originals[109] });
  });
});
