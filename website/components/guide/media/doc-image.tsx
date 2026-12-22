"use client";

import { useTranslations } from "next-intl";
import { useEffect, useRef, useState, type ImgHTMLAttributes } from "react";
import { DOC_MEDIA_ATTRIBUTE, DOC_MEDIA_IMAGE } from "./markers.ts";
import { MediaViewer } from "./media-viewer.tsx";
import { useMediaTrigger } from "./trigger.ts";

const ICON_MAX_SIZE = 48;

function pixelValue(value: string | number | undefined): number | undefined {
  if (typeof value === "number") {
    return value;
  }
  if (typeof value === "string" && /^\s*\d+/.test(value)) {
    return Number.parseInt(value, 10);
  }
  return undefined;
}

function isDeclaredIcon(
  props: ImgHTMLAttributes<HTMLImageElement>,
  width: string | number | undefined,
  height: string | number | undefined,
  className: string | undefined,
): boolean {
  if (props["aria-hidden"] === true || props["aria-hidden"] === "true") {
    return true;
  }
  if (
    className &&
    /(?:^|\s)(?:icon|emoji)(?:\b|-)|\binline-icon\b/i.test(className)
  ) {
    return true;
  }
  const dimensions = [pixelValue(width), pixelValue(height)].filter(
    (value): value is number => value !== undefined && value > 0,
  );
  return (
    dimensions.length > 0 && dimensions.every((value) => value <= ICON_MAX_SIZE)
  );
}

export function DocZoomImage({
  className,
  src,
  alt,
  width,
  height,
  ...props
}: ImgHTMLAttributes<HTMLImageElement>) {
  const t = useTranslations("guideMedia");
  const imageRef = useRef<HTMLImageElement>(null);
  const [open, setOpen] = useState(false);
  const declaredIcon = isDeclaredIcon(props, width, height, className);
  const [icon, setIcon] = useState(declaredIcon);
  const [enhanced, setEnhanced] = useState(false);
  const trigger = useMediaTrigger(() => setOpen(true));

  useEffect(() => {
    const image = imageRef.current;
    if (!image) {
      return;
    }
    function evaluate() {
      const linked = image?.closest("a") !== null;
      const tiny =
        image !== null &&
        image.naturalWidth > 0 &&
        image.naturalHeight > 0 &&
        Math.max(image.naturalWidth, image.naturalHeight) <= ICON_MAX_SIZE;
      const isIcon = declaredIcon || tiny;
      setIcon(isIcon);
      setEnhanced(!linked && !isIcon);
    }
    evaluate();
    image.addEventListener("load", evaluate);
    return () => image.removeEventListener("load", evaluate);
  }, [declaredIcon, src]);

  if (typeof src !== "string") {
    return (
      <img
        {...props}
        src={src}
        alt={alt}
        width={width}
        height={height}
        className={className}
      />
    );
  }

  const classes = [className, "rounded-lg"].filter(Boolean).join(" ");
  const label = alt ? t("openImage", { alt }) : t("openImageFallback");

  return (
    <>
      <span
        {...(icon ? {} : { [DOC_MEDIA_ATTRIBUTE]: DOC_MEDIA_IMAGE })}
        className={icon ? undefined : "inline-block max-w-full"}
      >
        <img
          {...props}
          {...(enhanced ? trigger : {})}
          ref={imageRef}
          src={src}
          alt={alt}
          width={width}
          height={height}
          role={enhanced ? "button" : undefined}
          tabIndex={enhanced ? 0 : undefined}
          aria-label={enhanced ? label : undefined}
          className={
            enhanced
              ? `${classes} cursor-zoom-in focus:outline-none focus-visible:outline-solid focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-kumo-brand`
              : classes
          }
        />
      </span>
      {enhanced ? (
        <MediaViewer
          open={open}
          onOpenChange={setOpen}
          media={{ kind: "image", src, alt }}
          triggerRef={imageRef}
        />
      ) : null}
    </>
  );
}
