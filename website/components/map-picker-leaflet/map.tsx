"use client";

import { useEffect } from "react";
import L from "leaflet";
import {
  MapContainer,
  Marker,
  TileLayer,
  useMap,
  useMapEvents,
} from "react-leaflet";
import "leaflet/dist/leaflet.css";
import { MAP_HEIGHT } from "./map-height";

export type MapPoint = { lat: number; lon: number };

const WORLD_CENTER: L.LatLngTuple = [20, 0];
const WORLD_ZOOM = 2;
const POINT_ZOOM = 13;

const pinIcon = L.divIcon({
  className: "",
  html: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 32" width="30" height="40" style="display:block;filter:drop-shadow(0 1px 2px rgba(0,0,0,.4))"><path d="M12 0C5.4 0 0 5.2 0 11.7 0 20 12 32 12 32s12-12 12-20.3C24 5.2 18.6 0 12 0z" fill="#e5484d"/><circle cx="12" cy="11.5" r="4.5" fill="#fff"/></svg>',
  iconSize: [30, 40],
  iconAnchor: [15, 40],
});

function toPoint(latlng: L.LatLng): MapPoint {
  const wrapped = latlng.wrap();
  return {
    lat: Number(wrapped.lat.toFixed(4)),
    lon: Number(wrapped.lng.toFixed(4)),
  };
}

function ClickToPlace({ onPoint }: { onPoint: (point: MapPoint) => void }) {
  useMapEvents({
    click: (event) => onPoint(toPoint(event.latlng)),
  });
  return null;
}

function KeepSized() {
  const map = useMap();
  useEffect(() => {
    const container = map.getContainer();
    const observer = new ResizeObserver(() => map.invalidateSize());
    observer.observe(container);
    const timer = window.setTimeout(() => map.invalidateSize(), 150);
    return () => {
      observer.disconnect();
      window.clearTimeout(timer);
    };
  }, [map]);
  return null;
}

function FollowFocus({ focus }: { focus: MapPoint | null }) {
  const map = useMap();
  useEffect(() => {
    if (focus) map.setView([focus.lat, focus.lon], POINT_ZOOM);
  }, [map, focus]);
  return null;
}

export function LeafletMap({
  point,
  initial,
  focus,
  onPoint,
}: {
  point: MapPoint | null;
  initial: MapPoint | null;
  focus: MapPoint | null;
  onPoint: (point: MapPoint) => void;
}) {
  return (
    <div
      className={`relative isolate z-0 ${MAP_HEIGHT} w-full overflow-hidden rounded-lg`}
    >
      <MapContainer
        center={initial ? [initial.lat, initial.lon] : WORLD_CENTER}
        zoom={initial ? POINT_ZOOM : WORLD_ZOOM}
        minZoom={1}
        worldCopyJump
        className="h-full w-full"
      >
        <TileLayer
          attribution='&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors'
          url="https://tile.openstreetmap.org/{z}/{x}/{y}.png"
          maxZoom={19}
        />
        <KeepSized />
        <FollowFocus focus={focus} />
        <ClickToPlace onPoint={onPoint} />
        {point ? (
          <Marker
            draggable
            icon={pinIcon}
            position={[point.lat, point.lon]}
            eventHandlers={{
              dragend: (event) =>
                onPoint(toPoint((event.target as L.Marker).getLatLng())),
            }}
          />
        ) : null}
      </MapContainer>
    </div>
  );
}
