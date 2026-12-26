"use client";

import { useState } from "react";

export type AnswerOrder = {
  /** Numbers a read when it starts. */
  begin: () => number;
  /** Whether an answer with a higher number than `order` was applied. */
  outdated: (order: number) => boolean;
  /** False when `order` is outdated; otherwise remembers it as applied. */
  accept: (order: number) => boolean;
};

function createAnswerOrder(): AnswerOrder {
  let started = 0;
  let applied = 0;
  const outdated = (order: number) => order < applied;
  return {
    begin: () => ++started,
    outdated,
    accept: (order) => {
      if (outdated(order)) return false;
      applied = order;
      return true;
    },
  };
}

/**
 * Keeps a slow read from overwriting newer data: a reload that started before an
 * install or a restore would otherwise hide its result and stop the polling.
 *
 * A read calls `begin` before its request and `accept` before it applies the
 * answer. An action calls both when its answer arrives, so every read that
 * started earlier is dropped.
 */
export function useAnswerOrder(): AnswerOrder {
  const [answerOrder] = useState(createAnswerOrder);
  return answerOrder;
}
