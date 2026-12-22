const basePath = process.env.NEXT_PUBLIC_BASE_PATH || "";

export function homeHref(locale: string) {
  return `${basePath}/${locale}/`;
}

export function guideHref(locale: string) {
  return `${basePath}/${locale}/guide/`;
}

export function apiHref(locale: string) {
  return `${basePath}/${locale}/api-explorer/`;
}

export function companionHref(locale: string) {
  return `${basePath}/${locale}/companion/`;
}

export function companionSettingsHref(locale: string) {
  return `${basePath}/${locale}/companion/#settings`;
}

export function companionLogsHref(locale: string) {
  return `${basePath}/${locale}/companion/#logs`;
}

export function companionOtaHref(locale: string) {
  return `${basePath}/${locale}/companion/#ota`;
}

export function companionDictionariesHref(locale: string) {
  return `${basePath}/${locale}/companion/#dictionaries`;
}

export function rustApiHref(locale: string) {
  return `${basePath}/${locale}/api/cadmus_core/`;
}

export function storybookHref(locale: string) {
  return `${basePath}/${locale}/storybook/`;
}
