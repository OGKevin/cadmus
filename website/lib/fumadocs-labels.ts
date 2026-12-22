type GuideLabels = {
  onThisPage: string;
  editPage: string;
  previousPage: string;
  nextPage: string;
  skipToContent: string;
  noHeadings: string;
};

type SearchLabels = { trigger: string };

/** Keys match Fumadocs' `useTranslations` note suffixes. */
export function fumadocsTranslations(
  guide: GuideLabels,
  guideSearch: SearchLabels,
): Record<string, string> {
  return {
    "On this page(table of contents)": guide.onThisPage,
    "No Headings(table of contents)": guide.noHeadings,
    "Edit on GitHub(edit page)": guide.editPage,
    "Previous Page(pagination)": guide.previousPage,
    "Next Page(pagination)": guide.nextPage,
    "Open Search(search trigger)(aria-label)": guideSearch.trigger,
    "Skip to Content(skip link)": guide.skipToContent,
  };
}
