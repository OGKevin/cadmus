import {
  cancelDictionaryUpload,
  finishDictionaryUpload,
  sendDictionaryUploadPart,
  startDictionaryUpload,
  type SendPartInput,
  type StartUploadInput,
  type UploadFinish,
  type UploadStart,
} from "@/lib/companion-dictionary-uploads";

export type CompanionUploadApi = {
  start: (
    token: string,
    input: StartUploadInput,
    signal?: AbortSignal,
  ) => Promise<UploadStart>;
  sendPart: (
    token: string,
    input: SendPartInput,
    signal?: AbortSignal,
  ) => Promise<void>;
  finish: (
    token: string,
    upload: string,
    signal?: AbortSignal,
  ) => Promise<UploadFinish>;
  cancel: (
    token: string,
    upload: string,
    signal?: AbortSignal,
  ) => Promise<void>;
};

export const liveUploadApi: CompanionUploadApi = {
  start: startDictionaryUpload,
  sendPart: sendDictionaryUploadPart,
  finish: finishDictionaryUpload,
  cancel: cancelDictionaryUpload,
};
