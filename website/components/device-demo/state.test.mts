import assert from "node:assert/strict";
import { test } from "node:test";

import {
  createDemoReducer,
  initialDemoState,
  shelfPageCount,
  type Book,
  type DemoState,
} from "./state.ts";

function book(id: string, chapterPages: number[]): Book {
  return {
    id,
    title: id,
    author: "Author",
    kind: "EPUB",
    size: "1 K",
    progress: "new",
    chapters: chapterPages.map((pages, index) => ({
      title: `Chapter ${index + 1}`,
      pages: Array.from({ length: pages }, () => ["text"]),
    })),
  };
}

const chapterBook = book("chapter-book", [2, 3, 1]);
const books: Book[] = [
  chapterBook,
  ...Array.from({ length: 9 }, (_, index) => book(`book-${index + 1}`, [1])),
];
const reduce = createDemoReducer(books);

function reader(page: number, state: DemoState = initialDemoState): DemoState {
  return {
    ...state,
    view: "reader",
    bookId: chapterBook.id,
    page,
    bars: false,
  };
}

test("shelf pages do not move past the first and last page", () => {
  assert.equal(shelfPageCount(books), 2);

  const first: DemoState = { ...initialDemoState, shelfPage: 0 };
  assert.equal(reduce(first, { type: "turn", direction: -1 }), first);

  const last: DemoState = { ...initialDemoState, shelfPage: 1 };
  assert.equal(reduce(last, { type: "turn", direction: 1 }), last);
});

test("book pages do not move past the first and last page", () => {
  const first = reader(0);
  assert.equal(reduce(first, { type: "turn", direction: -1 }), first);

  const last = reader(5);
  assert.equal(reduce(last, { type: "turn", direction: 1 }), last);
});

test("opening a book starts at its first page with the bars hidden", () => {
  const state: DemoState = {
    ...initialDemoState,
    shelfPage: 1,
    bars: true,
  };
  const opened = reduce(state, { type: "open", bookId: chapterBook.id });
  assert.equal(opened.view, "reader");
  assert.equal(opened.bookId, chapterBook.id);
  assert.equal(opened.page, 0);
  assert.equal(opened.bars, false);
});

test("returning home keeps the shelf page", () => {
  const state = reader(3, { ...initialDemoState, shelfPage: 1, bars: true });
  const home = reduce(state, { type: "home" });
  assert.equal(home.view, "home");
  assert.equal(home.shelfPage, 1);
  assert.equal(home.bars, false);
});

test("chapter forward goes to the next chapter start and stays on the last chapter", () => {
  assert.equal(reduce(reader(0), { type: "chapter", direction: 1 }).page, 2);
  assert.equal(reduce(reader(1), { type: "chapter", direction: 1 }).page, 2);
  assert.equal(reduce(reader(2), { type: "chapter", direction: 1 }).page, 5);
  assert.equal(reduce(reader(5), { type: "chapter", direction: 1 }).page, 5);
});

test("chapter back goes to the current chapter start before the previous chapter", () => {
  assert.equal(reduce(reader(3), { type: "chapter", direction: -1 }).page, 2);
  assert.equal(reduce(reader(2), { type: "chapter", direction: -1 }).page, 0);
  assert.equal(reduce(reader(0), { type: "chapter", direction: -1 }).page, 0);
});

test("chapter jumps do nothing in the library", () => {
  const state: DemoState = { ...initialDemoState, shelfPage: 1 };
  assert.equal(reduce(state, { type: "chapter", direction: 1 }), state);
  assert.equal(reduce(state, { type: "chapter", direction: -1 }), state);
});
