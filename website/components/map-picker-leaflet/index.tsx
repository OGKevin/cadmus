"use client";

import { useState } from "react";
import dynamic from "next/dynamic";
import { Button } from "@cloudflare/kumo/components/button";
import { Dialog } from "@cloudflare/kumo/components/dialog";
import { Loader } from "@cloudflare/kumo/components/loader";
import { useTranslations } from "next-intl";
import { draftReady } from "@/lib/input-mask";
import type { MapPoint } from "./map";
import { MAP_HEIGHT } from "./map-height";
import { PlaceSearch } from "./place-search";

const LeafletMap = dynamic(() => import("./map").then((m) => m.LeafletMap), {
  ssr: false,
  loading: () => (
    <div
      className={`flex ${MAP_HEIGHT} w-full items-center justify-center rounded-lg bg-kumo-tint`}
    >
      <Loader />
    </div>
  ),
});

function parsePoint(value: string): MapPoint | null {
  if (value.trim() === "" || !draftReady("coordinates", value)) return null;
  const [lat, lon] = value.split(",").map((part) => Number(part.trim()));
  return { lat, lon };
}

function PickerDialog({
  value,
  onPick,
  onClose,
}: {
  value: string;
  onPick: (value: string) => void;
  onClose: () => void;
}) {
  const t = useTranslations("companion");
  const [initial] = useState(() => parsePoint(value));
  const [point, setPoint] = useState<MapPoint | null>(initial);
  const [focus, setFocus] = useState<MapPoint | null>(null);
  const formatted = point
    ? `${point.lat.toFixed(4)}, ${point.lon.toFixed(4)}`
    : null;

  return (
    <Dialog.Root
      open
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <Dialog className="flex flex-col gap-4 p-6" size="xl">
        <Dialog.Title className="text-lg font-semibold">
          {t("pickLocation")}
        </Dialog.Title>
        <Dialog.Description className="text-sm text-kumo-subtle">
          {t("pickLocationHint")}
        </Dialog.Description>
        <PlaceSearch
          onPlace={(place) => {
            setPoint(place);
            setFocus(place);
          }}
        />
        <LeafletMap
          focus={focus}
          initial={initial}
          point={point}
          onPoint={setPoint}
        />
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="font-mono text-sm text-kumo-subtle">
            {formatted ?? "-"}
          </span>
          <div className="flex flex-wrap justify-end gap-2">
            <Button type="button" variant="secondary" onClick={onClose}>
              {t("cancel")}
            </Button>
            <Button
              disabled={!formatted}
              type="button"
              variant="primary"
              onClick={() => {
                if (!formatted) return;
                onPick(formatted);
                onClose();
              }}
            >
              {t("useLocation")}
            </Button>
          </div>
        </div>
      </Dialog>
    </Dialog.Root>
  );
}

export function MapPickerLeaflet({
  value,
  disabled = false,
  onPick,
}: {
  value: string;
  disabled?: boolean;
  onPick: (value: string) => void;
}) {
  const t = useTranslations("companion");
  const [open, setOpen] = useState(false);

  return (
    <>
      <Button
        className="shrink-0"
        disabled={disabled}
        size="sm"
        type="button"
        variant="secondary"
        onClick={() => setOpen(true)}
      >
        {t("pickOnMap")}
      </Button>
      {open ? (
        <PickerDialog
          value={value}
          onClose={() => setOpen(false)}
          onPick={onPick}
        />
      ) : null}
    </>
  );
}
