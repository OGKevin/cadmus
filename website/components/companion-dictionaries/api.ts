import {
  cancelInstall,
  deleteDictionary,
  getDictionariesOverview,
  getInstallOptions,
  installDictionary,
  listAvailableDictionaries,
  refreshDictionaries,
  type AvailableDictionary,
  type DictionariesOverview,
  type InstallOption,
} from "@/lib/companion";

export type CompanionDictionariesApi = {
  getOverview: (token: string) => Promise<DictionariesOverview>;
  listAvailable: (token: string) => Promise<AvailableDictionary[]>;
  refresh: (token: string) => Promise<DictionariesOverview>;
  getInstallOptions: (token: string, id: string) => Promise<InstallOption[]>;
  install: (
    token: string,
    id: string,
    etymologies: boolean,
  ) => Promise<DictionariesOverview>;
  cancel: (token: string, id: string) => Promise<DictionariesOverview>;
  remove: (token: string, id: string) => Promise<DictionariesOverview>;
};

export const liveDictionariesApi: CompanionDictionariesApi = {
  getOverview: getDictionariesOverview,
  listAvailable: listAvailableDictionaries,
  refresh: refreshDictionaries,
  getInstallOptions,
  install: installDictionary,
  cancel: cancelInstall,
  remove: deleteDictionary,
};
