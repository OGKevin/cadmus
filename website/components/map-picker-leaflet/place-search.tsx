"use client";

import { useEffect, useState } from "react";
import { Input } from "@cloudflare/kumo/components/input";
import { Text } from "@cloudflare/kumo/components/text";
import { useLocale, useTranslations } from "next-intl";
import type { MapPoint } from "./map";

const SEARCH_URL = "https://geocoding-api.open-meteo.com/v1/search";
const SEARCH_DELAY_MS = 400;
const MIN_QUERY_LENGTH = 2;

type Place = {
  id: number;
  name: string;
  latitude: number;
  longitude: number;
  country?: string;
  admin1?: string;
};

type SearchState =
  | { query: string; status: "done"; places: Place[] }
  | { query: string; status: "failed" };

function placeDetail(place: Place) {
  return [place.admin1, place.country].filter(Boolean).join(", ");
}

export function PlaceSearch({
  onPlace,
}: {
  onPlace: (point: MapPoint) => void;
}) {
  const t = useTranslations("companion");
  const locale = useLocale();
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<SearchState | null>(null);
  const trimmed = query.trim();
  const searching = trimmed.length >= MIN_QUERY_LENGTH;

  useEffect(() => {
    if (!searching) return;
    const abort = new AbortController();
    const timer = window.setTimeout(async () => {
      const url = new URL(SEARCH_URL);
      url.search = new URLSearchParams({
        name: trimmed,
        count: "5",
        language: locale,
        format: "json",
      }).toString();
      try {
        const response = await fetch(url, { signal: abort.signal });
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        const body = (await response.json()) as { results?: Place[] };
        setResult({
          query: trimmed,
          status: "done",
          places: body.results ?? [],
        });
      } catch {
        if (!abort.signal.aborted)
          setResult({ query: trimmed, status: "failed" });
      }
    }, SEARCH_DELAY_MS);
    return () => {
      abort.abort();
      window.clearTimeout(timer);
    };
  }, [trimmed, searching, locale]);

  const current = searching && result?.query === trimmed ? result : null;

  return (
    <div className="relative">
      <Input
        aria-label={t("searchPlace")}
        autoComplete="off"
        className="w-full"
        placeholder={t("searchPlace")}
        type="search"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
      />
      {current ? (
        <div className="absolute inset-x-0 top-full z-10 mt-1 overflow-hidden rounded-lg border border-kumo-line bg-kumo-base shadow-lg">
          {current.status === "failed" ? (
            <div className="px-3 py-2">
              <Text variant="error" size="sm">
                {t("searchError")}
              </Text>
            </div>
          ) : current.places.length === 0 ? (
            <div className="px-3 py-2">
              <Text variant="secondary" size="sm">
                {t("searchNoResults")}
              </Text>
            </div>
          ) : (
            <ul className="flex flex-col divide-y divide-kumo-line">
              {current.places.map((place) => (
                <li key={place.id}>
                  <button
                    className="flex w-full flex-col items-start px-3 py-2 text-left hover:bg-kumo-tint focus-visible:bg-kumo-tint focus-visible:outline-none"
                    type="button"
                    onClick={() => {
                      setQuery("");
                      onPlace({ lat: place.latitude, lon: place.longitude });
                    }}
                  >
                    <Text>{place.name}</Text>
                    <Text variant="secondary" size="sm">
                      {placeDetail(place)}
                    </Text>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      ) : null}
    </div>
  );
}
