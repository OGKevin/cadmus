export type SearchSectionRecord = {
  title: string;
  anchor?: string;
  content: string;
};

export type SearchPageRecord = {
  id: string;
  locale: string;
  section: string;
  title: string;
  url: string;
  content: string;
  sections: SearchSectionRecord[];
};

export type DocsSearchIndex = {
  version: 1;
  pages: SearchPageRecord[];
};
