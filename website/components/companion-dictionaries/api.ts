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
import {
  lookUp,
  suggest,
  type LookUpResponse,
} from "@/lib/companion-dictionary-lookup";

export type CompanionDictionariesApi = {
  getOverview: (token: string) => Promise<DictionariesOverview>;
  listAvailable: (token: string) => Promise<AvailableDictionary[]>;
  refresh: (token: string, onlyIfDue: boolean) => Promise<DictionariesOverview>;
  getInstallOptions: (token: string, id: string) => Promise<InstallOption[]>;
  install: (
    token: string,
    id: string,
    etymologies: boolean,
  ) => Promise<DictionariesOverview>;
  cancel: (token: string, id: string) => Promise<DictionariesOverview>;
  remove: (token: string, id: string) => Promise<DictionariesOverview>;
  lookUp: (
    token: string,
    word: string,
    dictionary?: string,
    signal?: AbortSignal,
  ) => Promise<LookUpResponse>;
  suggest: (
    token: string,
    prefix: string,
    dictionary?: string,
    signal?: AbortSignal,
  ) => Promise<string[]>;
};

export const liveDictionariesApi: CompanionDictionariesApi = {
  getOverview: getDictionariesOverview,
  listAvailable: listAvailableDictionaries,
  refresh: (token, onlyIfDue) => refreshDictionaries(token, onlyIfDue),
  getInstallOptions,
  install: installDictionary,
  cancel: cancelInstall,
  remove: deleteDictionary,
  lookUp,
  suggest,
};
