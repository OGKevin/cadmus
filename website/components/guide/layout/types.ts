import type { GuideNode, GuideSectionKey } from "@/lib/guide/types";

export type GuideSectionView = {
  id: GuideSectionKey;
  label: string;
  items: GuideNode[];
};
