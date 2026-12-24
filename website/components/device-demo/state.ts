export type Direction = -1 | 1;

export interface Chapter {
  title: string;
  /** One entry per screen page; each page is a list of paragraphs. */
  pages: string[][];
}

export interface Book {
  id: string;
  title: string;
  author: string;
  kind: "EPUB" | "PDF" | "CBZ" | "DJVU";
  size: string;
  /** `new` and `finished` draw the round marks of the Home view, a number draws the bar. */
  progress: "new" | "finished" | number;
  chapters: Chapter[];
}

export interface DemoState {
  view: "home" | "reader";
  shelfPage: number;
  bookId: string | null;
  /** Page the reader is on, counted over the whole book. */
  page: number;
  bars: boolean;
}

export type DemoAction =
  | { type: "turn"; direction: Direction }
  | { type: "chapter"; direction: Direction }
  | { type: "open"; bookId: string }
  | { type: "home" }
  | { type: "toggleBars" }
  | { type: "reset" };

export const BOOKS_PER_SHELF_PAGE = 8;

export const initialDemoState: DemoState = {
  view: "home",
  shelfPage: 0,
  bookId: null,
  page: 0,
  bars: false,
};

export function shelfPageCount(books: readonly Book[]): number {
  return Math.max(1, Math.ceil(books.length / BOOKS_PER_SHELF_PAGE));
}

export function bookPageCount(book: Book): number {
  return book.chapters.reduce((sum, chapter) => sum + chapter.pages.length, 0);
}

export function chapterStarts(book: Book): number[] {
  let start = 0;
  return book.chapters.map((chapter) => {
    const current = start;
    start += chapter.pages.length;
    return current;
  });
}

export function chapterIndexAt(book: Book, page: number): number {
  return chapterStarts(book).findLastIndex((start) => start <= page);
}

function turnTarget(page: number, direction: Direction, count: number) {
  return Math.min(count - 1, Math.max(0, page + direction));
}

function chapterTarget(book: Book, page: number, direction: Direction) {
  const starts = chapterStarts(book);
  return direction === 1
    ? starts.find((start) => start > page)
    : starts.findLast((start) => start < page);
}

export function createDemoReducer(books: readonly Book[]) {
  return (state: DemoState, action: DemoAction): DemoState => {
    const book = books.find((candidate) => candidate.id === state.bookId);
    switch (action.type) {
      case "turn": {
        if (state.view === "home") {
          const shelfPage = turnTarget(
            state.shelfPage,
            action.direction,
            shelfPageCount(books),
          );
          return shelfPage === state.shelfPage
            ? state
            : { ...state, shelfPage };
        }
        if (!book) return state;
        const page = turnTarget(
          state.page,
          action.direction,
          bookPageCount(book),
        );
        return page === state.page ? state : { ...state, page };
      }
      case "chapter": {
        if (state.view !== "reader" || !book) return state;
        const page = chapterTarget(book, state.page, action.direction);
        return page === undefined ? state : { ...state, page };
      }
      case "open":
        return {
          ...state,
          view: "reader",
          bookId: action.bookId,
          page: 0,
          bars: false,
        };
      case "home":
        return { ...state, view: "home", bars: false };
      case "toggleBars":
        return state.view === "reader"
          ? { ...state, bars: !state.bars }
          : state;
      case "reset":
        return initialDemoState;
    }
  };
}
