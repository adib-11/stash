export type Highlight = {
  quote: string;
  captured: number;
  annotation: string;
  snapshot?: string;
  snapshotCaptured?: number;
  source?: string;
  start?: number;
  prefix?: string;
  suffix?: string;
  detached?: boolean;
};

export type Passage = { start: number; quote: string; snapshot: string };

export function selectedPassage(article: HTMLElement, version: {text:string; snapshot:string}): Passage | undefined {
  const selection = window.getSelection();
  if (!selection || selection.rangeCount !== 1 || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  if (!article.contains(range.startContainer) || !article.contains(range.endContainer)) return;
  // Measure across inline search marks, including emoji and line breaks.
  const before = range.cloneRange();
  before.selectNodeContents(article);
  before.setEnd(range.startContainer, range.startOffset);
  const start = before.toString().length;
  const quote = range.toString();
  if (!quote.trim() || !version.text.startsWith(quote, start)) return;
  return { start, quote, snapshot: version.snapshot };
}

export function locate<T extends {snapshot:string; text:string}>(h: Highlight, versions: T[]) {
  const { snapshot, start, quote } = h;
  if (!snapshot || h.detached || start === undefined || !Number.isSafeInteger(start) || start < 0) return;
  return versions.find(v => v.snapshot === snapshot && v.text.startsWith(quote, start));
}

export function matchingHighlights(rows: Highlight[], query: string) {
  const term = query.trim().normalize().toLowerCase();
  return rows.filter(h => [h.quote, h.annotation, h.source].some(
    value => typeof value === "string" && value.normalize().toLowerCase().includes(term)
  ));
}
