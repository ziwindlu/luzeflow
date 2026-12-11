import DnsOutlinedIcon from '@mui/icons-material/DnsOutlined'
import ForkRightOutlinedIcon from '@mui/icons-material/ForkRightOutlined'
import HomeOutlinedIcon from '@mui/icons-material/HomeOutlined'
import LanguageOutlinedIcon from '@mui/icons-material/LanguageOutlined'
import LanOutlinedIcon from '@mui/icons-material/LanOutlined'
import LinkOutlinedIcon from '@mui/icons-material/LinkOutlined'
import LockOpenOutlinedIcon from '@mui/icons-material/LockOpenOutlined'
import RouteOutlinedIcon from '@mui/icons-material/RouteOutlined'
import RouterOutlinedIcon from '@mui/icons-material/RouterOutlined'
import RuleOutlinedIcon from '@mui/icons-material/RuleOutlined'
import SettingsOutlinedIcon from '@mui/icons-material/SettingsOutlined'
import SubjectOutlinedIcon from '@mui/icons-material/SubjectOutlined'
import WifiOutlinedIcon from '@mui/icons-material/WifiOutlined'
import { type ComponentType, type ReactNode } from 'react'

import ConnectionsSvg from '@/assets/image/itemicon/connections.svg?react'
import HomeSvg from '@/assets/image/itemicon/home.svg?react'
import LogsSvg from '@/assets/image/itemicon/logs.svg?react'
import ProfilesSvg from '@/assets/image/itemicon/profiles.svg?react'
import ProxiesSvg from '@/assets/image/itemicon/proxies.svg?react'
import RulesSvg from '@/assets/image/itemicon/rules.svg?react'
import SettingsSvg from '@/assets/image/itemicon/settings.svg?react'
import UnlockSvg from '@/assets/image/itemicon/unlock.svg?react'

import { navigationItems } from './_navigation-meta'
import ConnectionsPage from './connections'
import HomePage from './home'
import LogsPage from './logs'
import ChainsPage from './luzeflow-chains'
import GatewayPage from './luzeflow-gateway'
import RoutesPage from './luzeflow-routes'
import CustomRulesPage from './luzeflow-rules'
import TailscalePage from './luzeflow-tailscale'
import ProfilePage from './profiles'
import ProxyPage from './proxies'
import RulesPage from './rules'
import SettingPage from './settings'
import UnlockPage from './unlock'

type NavigationItem = {
  label: (typeof navigationItems)[keyof typeof navigationItems]['label']
  path: string
  icon: ReactNode[]
  Component: ComponentType
}

export const navItems: NavigationItem[] = [
  {
    ...navigationItems.home,
    icon: [<HomeOutlinedIcon key="mui" />, <HomeSvg key="svg" />],
    Component: HomePage,
  },
  {
    ...navigationItems.proxies,
    icon: [<WifiOutlinedIcon key="mui" />, <ProxiesSvg key="svg" />],
    Component: ProxyPage,
  },
  {
    ...navigationItems.profiles,
    icon: [<DnsOutlinedIcon key="mui" />, <ProfilesSvg key="svg" />],
    Component: ProfilePage,
  },
  {
    ...navigationItems.connections,
    icon: [<LanguageOutlinedIcon key="mui" />, <ConnectionsSvg key="svg" />],
    Component: ConnectionsPage,
  },
  {
    ...navigationItems.rules,
    icon: [<ForkRightOutlinedIcon key="mui" />, <RulesSvg key="svg" />],
    Component: RulesPage,
  },
  {
    ...navigationItems.routes,
    icon: [
      <RouteOutlinedIcon key="mui" />,
      <RouteOutlinedIcon key="color" color="primary" />,
    ],
    Component: RoutesPage,
  },
  {
    ...navigationItems.tailscale,
    icon: [
      <LanOutlinedIcon key="mui" />,
      <LanOutlinedIcon key="color" color="primary" />,
    ],
    Component: TailscalePage,
  },
  {
    ...navigationItems.chains,
    icon: [
      <LinkOutlinedIcon key="mui" />,
      <LinkOutlinedIcon key="color" color="primary" />,
    ],
    Component: ChainsPage,
  },
  {
    ...navigationItems.customRules,
    icon: [
      <RuleOutlinedIcon key="mui" />,
      <RuleOutlinedIcon key="color" color="primary" />,
    ],
    Component: CustomRulesPage,
  },
  {
    ...navigationItems.gateway,
    icon: [
      <RouterOutlinedIcon key="mui" />,
      <RouterOutlinedIcon key="color" color="primary" />,
    ],
    Component: GatewayPage,
  },
  {
    ...navigationItems.logs,
    icon: [<SubjectOutlinedIcon key="mui" />, <LogsSvg key="svg" />],
    Component: LogsPage,
  },
  {
    ...navigationItems.unlock,
    icon: [<LockOpenOutlinedIcon key="mui" />, <UnlockSvg key="svg" />],
    Component: UnlockPage,
  },
  {
    ...navigationItems.settings,
    icon: [<SettingsOutlinedIcon key="mui" />, <SettingsSvg key="svg" />],
    Component: SettingPage,
  },
]
