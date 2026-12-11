export const navigationItems = {
  home: { label: 'layout.components.navigation.tabs.home', path: '/' },
  proxies: {
    label: 'layout.components.navigation.tabs.proxies',
    path: '/proxies',
  },
  profiles: {
    label: 'layout.components.navigation.tabs.profiles',
    path: '/profile',
  },
  connections: {
    label: 'layout.components.navigation.tabs.connections',
    path: '/connections',
  },
  rules: { label: 'layout.components.navigation.tabs.rules', path: '/rules' },
  routes: {
    label: 'layout.components.navigation.tabs.routes',
    path: '/routes',
  },
  tailscale: {
    label: 'layout.components.navigation.tabs.tailscale',
    path: '/tailscale',
  },
  chains: {
    label: 'layout.components.navigation.tabs.chains',
    path: '/proxy-chains',
  },
  customRules: {
    label: 'layout.components.navigation.tabs.customRules',
    path: '/custom-rules',
  },
  gateway: {
    label: 'layout.components.navigation.tabs.gateway',
    path: '/gateway',
  },
  logs: { label: 'layout.components.navigation.tabs.logs', path: '/logs' },
  unlock: {
    label: 'layout.components.navigation.tabs.unlock',
    path: '/unlock',
  },
  settings: {
    label: 'layout.components.navigation.tabs.settings',
    path: '/settings',
  },
} as const
