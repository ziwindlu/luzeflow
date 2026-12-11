type DnsMapping = {
  domain: string;
  values: string[];
};

export type DnsConfig = {
  enabled: boolean;
  mode: "redir-host" | "fake-ip" | "normal";
  ipv6: boolean;
  nameservers: string[];
  bootstrapNameservers: string[];
  proxyNameservers: string[];
  directNameservers: string[];
  fallbackNameservers: string[];
  respectRules: boolean;
  directFollowPolicy: boolean;
  useHosts: boolean;
  useSystemHosts: boolean;
  fakeIpRange: string;
  fakeIpRange6: string;
  fakeIpFilterMode: "blacklist" | "whitelist" | "rule";
  fakeIpFilter: string[];
  policies: DnsMapping[];
  hosts: DnsMapping[];
};

export type DnsView = {
  source: "subscription" | "overlay" | "custom";
  inherited: DnsConfig;
  custom: DnsConfig | null;
};

type ListField =
  | "nameservers"
  | "bootstrapNameservers"
  | "proxyNameservers"
  | "directNameservers"
  | "fallbackNameservers"
  | "fakeIpFilter";

export type DnsMappingDraft = {
  id: number;
  domain: string;
  values: string;
};

export type DnsDraft = Omit<DnsConfig, ListField | "policies" | "hosts"> &
  Record<ListField, string> & {
    policies: DnsMappingDraft[];
    hosts: DnsMappingDraft[];
  };

function toDraftRows(entries: DnsMapping[]): DnsMappingDraft[] {
  return entries.map(({ domain, values }, id) => ({
    id,
    domain,
    values: values.join("\n"),
  }));
}

export function createDnsDraft(view: DnsView): DnsDraft {
  const config = view.custom ?? view.inherited;
  const firstEdit = view.custom === null;
  return {
    ...config,
    enabled: firstEdit || config.enabled,
    nameservers:
      firstEdit && config.nameservers.length === 0
        ? "system"
        : config.nameservers.join("\n"),
    bootstrapNameservers:
      firstEdit && config.bootstrapNameservers.length === 0
        ? "system"
        : config.bootstrapNameservers.join("\n"),
    proxyNameservers: config.proxyNameservers.join("\n"),
    directNameservers: config.directNameservers.join("\n"),
    fallbackNameservers: config.fallbackNameservers.join("\n"),
    fakeIpRange:
      firstEdit && !config.fakeIpRange.trim()
        ? "198.18.0.1/16"
        : config.fakeIpRange,
    fakeIpFilter: config.fakeIpFilter.join("\n"),
    policies: toDraftRows(config.policies),
    hosts: toDraftRows(config.hosts),
  };
}

function readLines(text: string): string[] {
  return text
    .split(/\r\n?|\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

function readRows(rows: DnsMappingDraft[], label: string) {
  const entries: DnsMapping[] = [];
  const domains = new Set<string>();
  for (const [index, row] of rows.entries()) {
    const domain = row.domain.trim();
    const values = readLines(row.values);
    if (!domain && values.length === 0) {
      continue;
    }
    if (!domain || values.length === 0) {
      return { error: `${label}第 ${index + 1} 条需要填写域名和值。` };
    }
    if (domains.has(domain)) {
      return { error: `${label}第 ${index + 1} 条的域名重复。` };
    }
    domains.add(domain);
    entries.push({ domain, values });
  }
  return { entries };
}

type DnsDraftResult =
  | { config: DnsConfig; error: null }
  | { config: null; error: string };

export function parseDnsDraft(draft: DnsDraft): DnsDraftResult {
  const nameservers = readLines(draft.nameservers);
  const bootstrapNameservers = readLines(draft.bootstrapNameservers);
  const proxyNameservers = readLines(draft.proxyNameservers);
  if (draft.enabled && !nameservers.length) {
    return { config: null, error: "启用解析器时至少需要一个主 DNS 服务器。" };
  }
  if (!bootstrapNameservers.length) {
    return { config: null, error: "至少需要一个引导 DNS 服务器。" };
  }
  if (draft.respectRules && !proxyNameservers.length) {
    return {
      config: null,
      error: "启用 DNS 查询遵循路由规则时，请填写代理节点 DNS。",
    };
  }

  const policies = readRows(draft.policies, "域名策略");
  if (policies.error !== undefined) {
    return { config: null, error: policies.error };
  }
  const hosts = readRows(draft.hosts, "Hosts");
  if (hosts.error !== undefined) {
    return { config: null, error: hosts.error };
  }

  return {
    error: null,
    config: {
      ...draft,
      nameservers,
      bootstrapNameservers,
      proxyNameservers,
      directNameservers: readLines(draft.directNameservers),
      fallbackNameservers: readLines(draft.fallbackNameservers),
      fakeIpRange: draft.fakeIpRange.trim(),
      fakeIpRange6: draft.fakeIpRange6.trim(),
      fakeIpFilter: readLines(draft.fakeIpFilter),
      policies: policies.entries,
      hosts: hosts.entries,
    },
  };
}

export async function saveDnsDraft(
  draft: DnsDraft,
  submit: (operation: {
    action: "saveDns";
    config: DnsConfig;
  }) => Promise<boolean>,
): Promise<DnsDraft | null> {
  const { config } = parseDnsDraft(draft);
  if (config && (await submit({ action: "saveDns", config }))) {
    return null;
  }
  return draft;
}
