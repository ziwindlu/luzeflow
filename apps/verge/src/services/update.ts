import {
  check,
  type CheckOptions,
  type Update,
} from '@tauri-apps/plugin-updater'

import config from '@root/src-tauri/tauri.conf.json'

export const hasUpdateChannel = config.plugins.updater.endpoints.length > 0

export const checkForUpdate = async (
  options?: CheckOptions,
): Promise<Update | null> => {
  if (!hasUpdateChannel) return null
  return check(options ?? {})
}
