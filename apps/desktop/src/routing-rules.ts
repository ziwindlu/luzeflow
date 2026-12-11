import type { Dispatch, SetStateAction } from "react";
import {
  type ProxyGroup,
  parseRules,
  type SubmitWorkbench,
  type WorkbenchRequest,
} from "./workbench";

export const DOMAIN_RULE_TYPES = [
  { value: "DOMAIN-SUFFIX", label: "域名后缀", placeholder: "example.com" },
  { value: "DOMAIN", label: "完整域名", placeholder: "api.example.com" },
  { value: "DOMAIN-KEYWORD", label: "域名关键字", placeholder: "example" },
] as const;

export type DomainRuleType = (typeof DOMAIN_RULE_TYPES)[number]["value"];

type DomainRuleInput = {
  kind: "domain";
  type: DomainRuleType;
  value: string;
  target: string;
};

export type RuleDraft = {
  expectedRules: string[];
  index: number | null;
  input: DomainRuleInput | { kind: "clash"; text: string };
};

export type SetRuleDraft = Dispatch<SetStateAction<RuleDraft | null>>;
export type RuleOrderAction = "up" | "down" | "remove";
type SaveUserRules = Extract<WorkbenchRequest, { action: "saveUserRules" }>;

function validCondition(type: DomainRuleType, value: string) {
  if (type === "DOMAIN-KEYWORD") {
    return /^[a-z0-9._-]+$/i.test(value);
  }
  return (
    value.length <= 253 &&
    value
      .split(".")
      .every((label) => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(label))
  );
}

export function domainRuleLine(input: DomainRuleInput) {
  return `${input.type},${input.value.trim().toLowerCase()},${input.target}`;
}

export function readDomainRule(rule: string): DomainRuleInput | null {
  const [type, value, target, ...extra] = rule
    .split(",")
    .map((part) => part.trim());
  const match = DOMAIN_RULE_TYPES.find(
    (choice) => choice.value === type.toUpperCase(),
  );
  return match &&
    value &&
    target &&
    !extra.length &&
    validCondition(match.value, value)
    ? { kind: "domain", type: match.value, value, target }
    : null;
}

export function ruleTargets(groups: ProxyGroup[]) {
  const names = groups
    .map(({ name }) => name)
    .filter((name) => name && name === name.trim() && !/[,\r\n]/.test(name));
  return [...new Set(["DIRECT", "REJECT", ...names])];
}

export function createRuleDraft(
  userRules: string[],
  targets: string[],
  options: { index?: number; raw?: boolean; sourceRule?: string } = {},
): RuleDraft {
  const index = options.index ?? null;
  const line = index === null ? (options.sourceRule ?? "") : userRules[index];
  const domain: DomainRuleInput | null =
    line === ""
      ? { kind: "domain", type: "DOMAIN-SUFFIX", value: "", target: "DIRECT" }
      : readDomainRule(line);
  return {
    expectedRules: [...userRules],
    index,
    input:
      !options.raw && domain && targets.includes(domain.target)
        ? domain
        : { kind: "clash", text: line },
  };
}

function sameRules(left: string[], right: string[]) {
  return (
    left.length === right.length &&
    left.every((rule, index) => rule === right[index])
  );
}

export function prepareRuleDraft(
  draft: RuleDraft,
  userRules: string[],
  targets: string[],
): { request: SaveUserRules | null; error: string | null; conflict?: true } {
  const { index, input, expectedRules } = draft;
  if (!sameRules(expectedRules, userRules)) {
    return {
      request: null,
      error: "已保存的自定义规则发生变化。草稿已保留，请根据最新列表重新编辑。",
      conflict: true,
    };
  }

  const parsed = parseRules(
    input.kind === "clash" ? input.text : domainRuleLine(input),
  );
  if (input.kind === "domain") {
    if (!validCondition(input.type, input.value.trim())) {
      return {
        request: null,
        error:
          input.type === "DOMAIN-KEYWORD"
            ? "请输入域名中的关键字，例如 example。"
            : "请输入有效的域名，例如 example.com。",
      };
    }
    if (!targets.includes(input.target)) {
      return { request: null, error: "此出站已不可用，请重新选择。" };
    }
  }
  if (parsed.error || parsed.rules.length === 0) {
    return {
      request: null,
      error: parsed.error ?? "请输入至少一条 Clash 规则。",
    };
  }
  if (index !== null && parsed.rules.length !== 1) {
    return {
      request: null,
      error: "每次编辑一条规则，批量粘贴请从新增入口开始。",
    };
  }

  const rules =
    index === null ? [...parsed.rules, ...expectedRules] : [...expectedRules];
  if (index !== null) {
    rules[index] = parsed.rules[0];
  }
  return {
    request: sameRules(rules, expectedRules)
      ? null
      : { action: "saveUserRules", expectedRules, rules },
    error: null,
  };
}

export async function saveRuleDraft(
  draft: RuleDraft,
  request: SaveUserRules,
  submit: SubmitWorkbench,
  setDraft: SetRuleDraft,
) {
  if (await submit(request)) {
    setDraft((current) => (current === draft ? null : current));
  }
}

export function updateRuleOrder(
  saved: string[],
  index: number,
  action: RuleOrderAction,
): SaveUserRules | null {
  if (index < 0 || index >= saved.length) {
    return null;
  }

  const rules = [...saved];
  if (action === "remove") {
    rules.splice(index, 1);
  } else {
    const other = index + (action === "up" ? -1 : 1);
    if (other < 0 || other >= saved.length) {
      return null;
    }
    [rules[index], rules[other]] = [rules[other], rules[index]];
  }

  return { action: "saveUserRules", expectedRules: saved, rules };
}

const SUBSCRIPTION_PAGE_SIZE = 50;

export function subscriptionRulePage(
  rules: string[],
  query: string,
  requestedPage: number,
) {
  const search = query.trim().toLowerCase();
  const matches = search
    ? rules.flatMap((rule, index) =>
        rule.toLowerCase().includes(search)
          ? [{ rule, number: index + 1 }]
          : [],
      )
    : null;
  const total = matches?.length ?? rules.length;
  const pageCount = Math.max(1, Math.ceil(total / SUBSCRIPTION_PAGE_SIZE));
  const page = Math.min(requestedPage, pageCount - 1);
  const start = page * SUBSCRIPTION_PAGE_SIZE;
  const end = start + SUBSCRIPTION_PAGE_SIZE;
  const lines =
    matches?.slice(start, end) ??
    rules.slice(start, end).map((rule, index) => ({
      rule,
      number: start + index + 1,
    }));
  return { lines, total, page, pageCount };
}
