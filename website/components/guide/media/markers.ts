export const DOC_MEDIA_ATTRIBUTE = "data-doc-media" as const;
export const DOC_MEDIA_IMAGE = "image" as const;
export const DOC_MEDIA_DIAGRAM = "diagram" as const;

export type DocMediaKind = typeof DOC_MEDIA_IMAGE | typeof DOC_MEDIA_DIAGRAM;

export const DOC_MEDIA_MARKERS = {
  attribute: DOC_MEDIA_ATTRIBUTE,
  image: DOC_MEDIA_IMAGE,
  diagram: DOC_MEDIA_DIAGRAM,
} as const;

export function docMediaMarker(kind: DocMediaKind) {
  return { [DOC_MEDIA_ATTRIBUTE]: kind } as const;
}
