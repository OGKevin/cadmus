"use client";

import type { CSSProperties, ReactNode } from "react";
import { useTranslations } from "next-intl";
import {
  BOOKS_PER_SHELF_PAGE,
  bookPageCount,
  chapterIndexAt,
  chapterStarts,
  shelfPageCount,
} from "./state";
import type { Book, DemoAction, DemoState, Direction } from "./state";
import { TOUR_BOOK_ID } from "./tour";
import { reader, sans, serif } from "./fonts";

const SMALL_BAR = "9.573cqw";
const BLACK_RULE = "0.158cqw solid #111";
const GREY_RULE = "0.12cqw solid #c2c2bc";

function pagePercent(page: number, pages: number): string {
  return ((100 * (page - 1)) / pages).toFixed(1);
}

function SearchIcon({ style }: { style?: CSSProperties }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 1408.5566 1408.5942"
      fill="currentColor"
      style={style}
    >
      <path d="m889.10238.05397328a511.99997 511.99997 0 0 0 -354.56225 149.93791672 511.99997 511.99997 0 0 0 -32 688.18757l-488.43773 488.43774c-18.8032 18.8026-18.8032 49.0711 0 67.8749 18.8035 18.8029 49.0717 18.8029 67.8752 0l488.18749-488.18824a511.99997 511.99997 0 0 0 688.43751-32.2492 511.99997 511.99997 0 0 0 0-724.06277 511.99997 511.99997 0 0 0 -369.50022-149.93791672zm13.5626 96.00031972a416 416 0 0 1 288.06242 121.812807 416 416 0 0 1 0 588.31236 416 416 0 0 1 -588.31239 0 416 416 0 0 1 0-588.31236 416 416 0 0 1 300.24997-121.812807z" />
    </svg>
  );
}

function FrontlightIcon({ style }: { style?: CSSProperties }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 1791.9994 1791.9996"
      fill="currentColor"
      style={style}
    >
      <path d="m895.99971-.00004621c-26.59107 0-47.99971 21.40736021-47.99971 47.99968021v319.999676c0 26.59264 21.40864 48.00096 47.99971 48.00096 26.5923 0 47.9997-21.40832 47.9997-48.00096v-319.999676c0-26.59232-21.4074-47.99968021-47.9997-47.99968021zm-599.62499 248.31295621c-12.26944 0-24.53568 4.728-33.9376 14.12416-18.80288 18.80416-18.80288 49.07232 0 67.8752l226.25024 226.24992c18.80256 18.80416 49.07104 18.80416 67.87488 0 18.80288-18.80384 18.80288-49.07104 0-67.87488l-226.24992-226.25024c-9.39968-9.43552-21.66944-14.12416-33.9376-14.12416zm1199.25028 0c-12.2695 0-24.5357 4.728-33.9377 14.12416l-226.2502 226.25024c-18.8038 18.80384-18.8038 49.07104 0 67.87488 18.8029 18.80416 49.0714 18.80416 67.8752 0l226.2499-226.24992c18.8042-18.80288 18.8042-49.07104 0-67.8752-9.3996-9.39968-21.6691-14.12416-33.9372-14.12416zm-599.62529 327.68704a320 320 0 0 0 -319.99971 319.99998 320 320 0 0 0 319.99971 319.99967 320 320 0 0 0 319.99969-319.99967 320 320 0 0 0 -319.99969-319.99998zm0 95.99936a223.99999 223.99999 0 0 1 224.00059 224.00062 223.99999 223.99999 0 0 1 -224.00059 224.00027 223.99999 223.99999 0 0 1 -224.00035-224.00027 223.99999 223.99999 0 0 1 224.00035-224.00062zm-848.00003 176.00092c-26.59136 0-47.99968 21.4071-47.99968 47.9997 0 26.5923 21.40832 47.9994 47.99968 47.9994h319.99968c26.59136 0 48.00064-21.4071 48.00064-47.9994 0-26.5926-21.40928-47.9997-48.00064-47.9997zm1376.00032 0c-26.5923 0-48.0006 21.4071-48.0006 47.9997 0 26.5923 21.4083 47.9994 48.0006 47.9994h320c26.5923 0 47.9994-21.4071 47.9994-47.9994 0-26.5926-21.4071-47.9997-47.9994-47.9997zm-901.37536 373.31257c-12.26816 0-24.53664 4.728-33.93728 14.1245l-226.25024 226.2503c-18.80288 18.8025-18.80288 49.071 0 67.8748 18.80288 18.8029 49.07232 18.8029 67.8752 0l226.24992-226.2502c18.80288-18.8038 18.80288-49.071 0-67.8749-9.39968-9.3997-21.66464-14.1245-33.9376-14.1245zm746.75006 0c-12.2717 0-24.5366 4.728-33.9376 14.1245-18.8038 18.8039-18.8038 49.0711 0 67.8749l226.2503 226.2502c18.8038 18.8029 49.0723 18.8029 67.8748 0 18.8042-18.8038 18.8042-49.0723 0-67.8748l-226.2499-226.2503c-9.3997-9.3997-21.6681-14.1245-33.9376-14.1245zm-373.37499 154.6864c-26.59107 0-47.99971 21.4084-47.99971 48.001v319.9997c0 26.5923 21.40864 47.9997 47.99971 47.9997 26.5923 0 47.9997-21.4074 47.9997-47.9997v-319.9997c0-26.5926-21.4074-48.001-47.9997-48.001z" />
    </svg>
  );
}

function MenuIcon({ style }: { style?: CSSProperties }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 1248 928"
      fill="currentColor"
      style={style}
    >
      <path d="m48 0c-26.592 0-48 21.408-48 48v .002c0 26.59201 21.408 48 48 48h1152c26.592 0 48-21.40799 48-48v-.002c0-26.592-21.408-48-48-48zm0 416c-26.592 0-48 21.408-48 48s21.408 48 48 48h1152c26.592 0 48-21.408 48-48s-21.408-48-48-48zm0 416c-26.592 0-48 21.408-48 48s21.408 48 48 48h1152c26.592 0 48-21.408 48-48s-21.408-48-48-48z" />
    </svg>
  );
}

function BackIcon({ style }: { style?: CSSProperties }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 1519.8822 1474.4765"
      fill="none"
      stroke="currentColor"
      strokeWidth="96"
      strokeLinecap="round"
      style={style}
    >
      <path d="m581.86616 1076.4554-513.983995-513.98371 513.983995-513.986877" />
      <path d="m67.882165 562.47169s576.000005.00001 864.000005 0c720.00003-.00001 720.00003 864.00001 0 864.00001" />
    </svg>
  );
}

function ArrowLeftIcon({ style }: { style?: CSSProperties }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 1600 1431.0194"
      fill="currentColor"
      style={style}
    >
      <path d="m736.0918.00514434a47.999998 47.999998 0 0 0 -34.64258 14.05468966v.002l-633.56445 633.568306-67.88477 67.88281 67.88477 67.8789 633.56445 633.56845a47.999998 47.999998 0 0 0 67.88281 0 47.999998 47.999998 0 0 0 .002-67.8828l-585.57231-585.56845h1368.23828c26.5096-.0003 48-21.4904 48-48 0-26.5095-21.4904-48-48-48h-1368.23438l585.56641-585.564446a47.999998 47.999998 0 0 0 .002-67.88477 47.999998 47.999998 0 0 0 -33.24218-14.05468966z" />
    </svg>
  );
}

function ArrowRightIcon({ style }: { style?: CSSProperties }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 1599.998 1431.0194"
      fill="currentColor"
      style={style}
    >
      <path d="m863.9062.00502934a47.999998 47.999998 0 0 1 34.6426 14.05468966v.002l633.5644 633.568361 67.8848 67.88288-67.8848 67.8789-633.5644 633.56844a47.999998 47.999998 0 0 1 -67.8828 0 47.999998 47.999998 0 0 1 0-67.8828l585.5723-585.56844h-1368.2383c-26.5096-.0003-48-21.4904-48-48 0-26.5095 21.4904-48 48-48h1368.2344l-585.5664-585.564521a47.999998 47.999998 0 0 1 0-67.88477 47.999998 47.999998 0 0 1 33.2422-14.05468966z" />
    </svg>
  );
}

function Battery() {
  return (
    <span
      aria-hidden="true"
      style={{ display: "inline-flex", alignItems: "center", flexShrink: 0 }}
    >
      <span
        style={{
          width: "4.4cqw",
          height: "2.3cqw",
          border: "0.2cqw solid #111",
          borderRadius: "0.4cqw",
          boxSizing: "border-box",
          padding: "0.22cqw",
          display: "flex",
        }}
      >
        <span
          style={{
            display: "block",
            width: "62%",
            height: "100%",
            background: "#6f6f6a",
          }}
        />
      </span>
      <span
        style={{
          width: "0.35cqw",
          height: "1.05cqw",
          background: "#111",
          marginLeft: "0.15cqw",
          borderRadius: "0 0.2cqw 0.2cqw 0",
        }}
      />
    </span>
  );
}

function TopBar({ left, title }: { left: ReactNode; title: string }) {
  return (
    <div
      style={{
        position: "relative",
        height: SMALL_BAR,
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        paddingLeft: "1.2cqw",
        paddingRight: "1.2cqw",
        boxSizing: "border-box",
        flexShrink: 0,
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "flex-start",
          width: "7.4cqw",
          height: "100%",
          flexShrink: 0,
        }}
      >
        {left}
      </div>
      <div
        style={{
          position: "absolute",
          left: "50%",
          transform: "translateX(-50%)",
          maxWidth: "54%",
          overflow: "hidden",
          textOverflow: "ellipsis",
          whiteSpace: "nowrap",
          fontSize: "2.75cqw",
        }}
      >
        {title}
      </div>
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: "1.5cqw",
          flexShrink: 0,
        }}
      >
        <span style={{ fontSize: "2.75cqw", whiteSpace: "nowrap" }}>17:30</span>
        <Battery />
        <FrontlightIcon style={{ width: "3.4cqw", height: "3.4cqw" }} />
        <MenuIcon style={{ width: "3.6cqw", height: "3.6cqw" }} />
      </div>
    </div>
  );
}

function ArrowButton({
  direction,
  onClick,
  hidden,
  label,
}: {
  direction: Direction;
  onClick: () => void;
  hidden?: boolean;
  label: string;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      onClick={onClick}
      disabled={hidden}
      style={{
        width: SMALL_BAR,
        height: SMALL_BAR,
        flexShrink: 0,
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        background: "transparent",
        border: 0,
        padding: 0,
        cursor: "pointer",
        visibility: hidden ? "hidden" : "visible",
      }}
    >
      {direction === -1 ? (
        <ArrowLeftIcon style={{ width: "4.4cqw", height: "4.4cqw" }} />
      ) : (
        <ArrowRightIcon style={{ width: "4.4cqw", height: "4.4cqw" }} />
      )}
    </button>
  );
}

function ProgressMark({ progress }: { progress: Book["progress"] }) {
  if (progress === "new") {
    return (
      <span
        aria-hidden="true"
        style={{
          display: "block",
          width: "2.9cqw",
          height: "2.9cqw",
          borderRadius: "999px",
          border: "0.26cqw solid currentColor",
          boxSizing: "border-box",
        }}
      />
    );
  }
  if (progress === "finished") {
    return (
      <span
        aria-hidden="true"
        style={{
          display: "block",
          width: "2.9cqw",
          height: "2.9cqw",
          borderRadius: "999px",
          background: "currentColor",
        }}
      />
    );
  }
  const share = Math.max(0, Math.min(1, progress));
  return (
    <span
      aria-hidden="true"
      style={{
        display: "block",
        width: "10cqw",
        height: "2.3cqw",
        borderRadius: "999px",
        border: "0.18cqw solid currentColor",
        boxSizing: "border-box",
        overflow: "hidden",
      }}
    >
      <span
        style={{
          display: "block",
          height: "100%",
          width: `${share * 100}%`,
          background: "currentColor",
          opacity: 0.55,
        }}
      />
    </span>
  );
}

interface ScreenProps {
  books: readonly Book[];
  state: DemoState;
  dispatch: (action: DemoAction) => void;
}

function HomeView({ books, state, dispatch }: ScreenProps) {
  const t = useTranslations("deviceDemo");
  const pageCount = shelfPageCount(books);
  const shelfPage = state.shelfPage;
  const first = shelfPage * BOOKS_PER_SHELF_PAGE;
  const shelfBooks = books.slice(first, first + BOOKS_PER_SHELF_PAGE);
  const rows = Array.from(
    { length: BOOKS_PER_SHELF_PAGE },
    (_, index) => shelfBooks[index] ?? null,
  );
  const categories = [
    { key: "essays", label: t("categories.essays") },
    { key: "history", label: t("categories.history") },
    { key: "novels", label: t("categories.novels") },
    { key: "plays", label: t("categories.plays") },
    { key: "science", label: t("categories.science") },
  ];
  const selectedCategory = "novels";

  return (
    <div
      style={{
        position: "absolute",
        inset: 0,
        display: "flex",
        flexDirection: "column",
      }}
    >
      <TopBar
        left={<SearchIcon style={{ width: "3.6cqw", height: "3.6cqw" }} />}
        title={t("sortBy", { method: t("sortMethodOpened") })}
      />
      <div
        aria-hidden="true"
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-around",
          height: "6.8cqw",
          background: "#e8e8e4",
          borderTop: BLACK_RULE,
          borderBottom: BLACK_RULE,
          boxSizing: "border-box",
          flexShrink: 0,
          fontSize: "2.7cqw",
        }}
      >
        {categories.map((category) =>
          category.key === selectedCategory ? (
            <span
              key={category.key}
              style={{
                background: "#fff",
                border: BLACK_RULE,
                borderRadius: "0.7cqw",
                padding: "0.35cqw 1.5cqw",
                boxSizing: "border-box",
              }}
            >
              {category.label}
            </span>
          ) : (
            <span key={category.key} style={{ padding: "0.35cqw 1.5cqw" }}>
              {category.label}
            </span>
          ),
        )}
      </div>
      <div
        style={{
          flex: 1,
          minHeight: 0,
          display: "grid",
          gridTemplateRows: "repeat(8, minmax(0, 1fr))",
        }}
      >
        {rows.map((book, index) => {
          const rule = index === 0 ? undefined : GREY_RULE;
          if (!book) {
            return (
              <div
                key={`empty-${index}`}
                style={{
                  borderTop: rule,
                  boxSizing: "border-box",
                }}
              />
            );
          }
          return (
            <button
              key={book.id}
              type="button"
              data-demo={book.id === TOUR_BOOK_ID ? "book" : undefined}
              onClick={() => dispatch({ type: "open", bookId: book.id })}
              style={{
                position: "relative",
                display: "flex",
                alignItems: "center",
                width: "100%",
                minHeight: 0,
                overflow: "hidden",
                padding: "0 4.4cqw",
                border: 0,
                borderTop: rule,
                boxSizing: "border-box",
                font: "inherit",
                textAlign: "left",
                cursor: "pointer",
              }}
            >
              <span
                style={{
                  flex: 1,
                  minWidth: 0,
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "center",
                  gap: "0.5cqw",
                }}
              >
                <span
                  className="truncate"
                  style={{
                    display: "block",
                    fontFamily: serif.style.fontFamily,
                    fontStyle: "italic",
                    fontSize: "4.1cqw",
                    lineHeight: 1.1,
                  }}
                >
                  {book.title}
                </span>
                <span
                  style={{
                    display: "block",
                    fontFamily: serif.style.fontFamily,
                    fontSize: "2.85cqw",
                    lineHeight: 1.15,
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                  }}
                >
                  {book.author}
                </span>
              </span>
              <span
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  width: "18cqw",
                  flexShrink: 0,
                }}
              >
                <ProgressMark progress={book.progress} />
              </span>
              <span
                style={{
                  display: "flex",
                  flexDirection: "column",
                  alignItems: "flex-end",
                  justifyContent: "center",
                  gap: "2.1cqw",
                  width: "14cqw",
                  height: "100%",
                  paddingRight: "0.3cqw",
                  boxSizing: "border-box",
                  flexShrink: 0,
                }}
              >
                <span
                  style={{
                    fontWeight: 700,
                    fontSize: "1.85cqw",
                    letterSpacing: "0.16em",
                    textTransform: "uppercase",
                    lineHeight: 1,
                    whiteSpace: "nowrap",
                  }}
                >
                  {book.kind}
                </span>
                <span
                  style={{
                    fontSize: "2.35cqw",
                    lineHeight: 1,
                    whiteSpace: "nowrap",
                  }}
                >
                  {book.size}
                </span>
              </span>
            </button>
          );
        })}
      </div>
      <div
        style={{
          height: SMALL_BAR,
          borderTop: BLACK_RULE,
          boxSizing: "border-box",
          display: "flex",
          alignItems: "center",
          flexShrink: 0,
        }}
      >
        <ArrowButton
          direction={-1}
          label={t("previousBooks")}
          hidden={shelfPage <= 0}
          onClick={() => dispatch({ type: "turn", direction: -1 })}
        />
        <span
          style={{
            flex: 1,
            minWidth: 0,
            paddingLeft: "1.2cqw",
            fontSize: "2.7cqw",
            overflow: "hidden",
            textOverflow: "ellipsis",
            whiteSpace: "nowrap",
          }}
        >
          {t("shelfLabel", {
            name: t("categories.novels"),
            count: books.length,
          })}
        </span>
        <span
          style={{
            flex: 1,
            minWidth: 0,
            paddingRight: "1.2cqw",
            textAlign: "right",
            fontSize: "2.7cqw",
            whiteSpace: "nowrap",
          }}
        >
          {t("pageLabel", {
            current: shelfPage + 1,
            total: pageCount,
            percent: pagePercent(shelfPage + 1, pageCount),
          })}
        </span>
        <ArrowButton
          direction={1}
          label={t("nextBooks")}
          hidden={shelfPage >= pageCount - 1}
          onClick={() => dispatch({ type: "turn", direction: 1 })}
        />
      </div>
    </div>
  );
}

function ReaderPane({
  book,
  state,
  dispatch,
}: {
  book: Book;
  state: DemoState;
  dispatch: (action: DemoAction) => void;
}) {
  const t = useTranslations("deviceDemo");
  const totalPages = bookPageCount(book);
  const chapterIndex = Math.max(0, chapterIndexAt(book, state.page));
  const chapter = book.chapters[chapterIndex] ?? {
    title: "",
    pages: [],
  };
  const chapterStart = chapterStarts(book)[chapterIndex] ?? 0;
  const pageInChapter = Math.max(0, state.page - chapterStart);
  const paragraphs = chapter.pages[pageInChapter] ?? [];
  const chapterPercent =
    chapter.pages.length > 0 ? (100 * pageInChapter) / chapter.pages.length : 0;

  return (
    <>
      <div
        lang="en"
        style={{
          position: "absolute",
          inset: 0,
          overflow: "hidden",
          padding: "11cqw 6.7cqw 6cqw",
          boxSizing: "border-box",
          fontFamily: reader.style.fontFamily,
          fontSize: "4.3cqw",
          lineHeight: 1.42,
          textAlign: "left",
          hyphens: "auto",
        }}
      >
        {pageInChapter === 0 && chapter.title ? (
          <h2
            style={{
              margin: "0 0 3cqw",
              textAlign: "center",
              fontWeight: 400,
              fontSize: "5cqw",
              lineHeight: 1.25,
            }}
          >
            {chapter.title}
          </h2>
        ) : null}
        {paragraphs.map((paragraph, index) => (
          <p
            key={index}
            style={{
              margin: "0 0 0.55em",
              textIndent: index === 0 ? 0 : "1.4em",
            }}
          >
            {paragraph}
          </p>
        ))}
      </div>

      <div
        style={{
          position: "absolute",
          inset: 0,
          display: "flex",
          zIndex: 10,
        }}
      >
        <button
          type="button"
          aria-label={t("previousPageTap")}
          onClick={() => dispatch({ type: "turn", direction: -1 })}
          style={{
            width: "30%",
            height: "100%",
            background: "transparent",
            border: 0,
            padding: 0,
            cursor: "pointer",
          }}
        />
        <button
          type="button"
          data-demo="middle"
          aria-label={t("toggleBars")}
          onClick={() => dispatch({ type: "toggleBars" })}
          style={{
            width: "40%",
            height: "100%",
            background: "transparent",
            border: 0,
            padding: 0,
            cursor: "pointer",
          }}
        />
        <button
          type="button"
          aria-label={t("nextPageTap")}
          onClick={() => dispatch({ type: "turn", direction: 1 })}
          style={{
            width: "30%",
            height: "100%",
            background: "transparent",
            border: 0,
            padding: 0,
            cursor: "pointer",
          }}
        />
      </div>

      {state.bars ? (
        <>
          <div
            style={{
              position: "absolute",
              top: 0,
              left: 0,
              right: 0,
              zIndex: 20,
              background: "#f4f4f0",
              borderBottom: BLACK_RULE,
            }}
          >
            <TopBar
              left={
                <button
                  type="button"
                  data-demo="back"
                  aria-label={t("back")}
                  onClick={() => dispatch({ type: "home" })}
                  style={{
                    width: "7.4cqw",
                    height: SMALL_BAR,
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    border: 0,
                    padding: 0,
                    cursor: "pointer",
                  }}
                >
                  <BackIcon style={{ width: "3.8cqw", height: "3.8cqw" }} />
                </button>
              }
              title={book.title}
            />
          </div>
          <div
            style={{
              position: "absolute",
              bottom: 0,
              left: 0,
              right: 0,
              zIndex: 20,
              height: SMALL_BAR,
              background: "#f4f4f0",
              borderTop: BLACK_RULE,
              display: "flex",
              alignItems: "center",
              boxSizing: "border-box",
            }}
          >
            <ArrowButton
              direction={-1}
              label={t("previousPageArrow")}
              hidden={state.page <= 0}
              onClick={() => dispatch({ type: "turn", direction: -1 })}
            />
            <span
              style={{
                flex: 1,
                minWidth: 0,
                paddingLeft: "1.2cqw",
                fontSize: "2.6cqw",
                overflow: "hidden",
                textOverflow: "ellipsis",
                whiteSpace: "nowrap",
              }}
            >
              {chapter.title
                ? `${chapter.title} (${chapterPercent.toFixed(1)}%)`
                : ""}
            </span>
            <span
              style={{
                width: "16cqw",
                flexShrink: 0,
                textAlign: "right",
                paddingRight: "1.2cqw",
                fontSize: "2.6cqw",
                whiteSpace: "nowrap",
              }}
            >
              {`${state.page + 1}/${totalPages} (${pagePercent(state.page + 1, totalPages)}%)`}
            </span>
            <ArrowButton
              direction={1}
              label={t("nextPageArrow")}
              hidden={state.page >= totalPages - 1}
              onClick={() => dispatch({ type: "turn", direction: 1 })}
            />
          </div>
        </>
      ) : null}
    </>
  );
}

export function CadmusScreen({
  books,
  state,
  dispatch,
  inverted,
  announce,
}: ScreenProps & {
  /** "auto" follows the site theme. */
  inverted: boolean | "auto";
  /** Off while the demo plays by itself, so a screen reader stays quiet. */
  announce: boolean;
}) {
  const t = useTranslations("deviceDemo");
  const book =
    state.view === "reader"
      ? (books.find((candidate) => candidate.id === state.bookId) ?? null)
      : null;
  const totalBookPages = book ? bookPageCount(book) : 0;
  const locationText =
    state.view === "reader" && book
      ? t("bookLocation", {
          title: book.title,
          current: state.page + 1,
          total: totalBookPages,
        })
      : t("libraryLocation", {
          current: state.shelfPage + 1,
          total: shelfPageCount(books),
        });

  return (
    <div
      className="device-demo-screen relative h-full w-full select-none overflow-hidden"
      data-inverted={inverted}
      style={{
        background: "#f4f4f0",
        color: "#111",
        fontFamily: sans.style.fontFamily,
      }}
    >
      {state.view === "reader" && book ? (
        <ReaderPane book={book} state={state} dispatch={dispatch} />
      ) : (
        <HomeView books={books} state={state} dispatch={dispatch} />
      )}

      <span
        aria-live={announce ? "polite" : "off"}
        style={{
          position: "absolute",
          width: "1px",
          height: "1px",
          padding: 0,
          margin: "-1px",
          overflow: "hidden",
          clip: "rect(0, 0, 0, 0)",
          whiteSpace: "nowrap",
          border: 0,
        }}
      >
        {locationText}
      </span>
    </div>
  );
}
