import localFont from "next/font/local";

export const sans = localFont({
  src: [
    {
      path: "./fonts/NotoSans-Regular.woff2",
      weight: "400",
      style: "normal",
    },
    {
      path: "./fonts/NotoSans-Bold.woff2",
      weight: "700",
      style: "normal",
    },
  ],
  display: "swap",
  fallback: ["system-ui", "sans-serif"],
});

export const serif = localFont({
  src: [
    {
      path: "./fonts/NotoSerif-Regular.woff2",
      weight: "400",
      style: "normal",
    },
    {
      path: "./fonts/NotoSerif-Italic.woff2",
      weight: "400",
      style: "italic",
    },
  ],
  display: "swap",
  fallback: ["Georgia", "serif"],
});

/** Book text. Follows `DEFAULT_FONT_FAMILY` in Cadmus; `fonts.test.mts` checks it. */
export const reader = localFont({
  src: "./fonts/Libron-Regular.woff2",
  weight: "400",
  style: "normal",
  display: "swap",
  fallback: ["Georgia", "serif"],
});
