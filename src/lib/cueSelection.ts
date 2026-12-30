export function selectCueIds(
  cueIds: string[],
  selectedIds: string[],
  anchorId: string,
  clickedId: string,
  toggle: boolean,
  range: boolean,
): { ids: string[]; anchor: string } {
  if (range && anchorId) {
    const start = cueIds.indexOf(anchorId);
    const end = cueIds.indexOf(clickedId);
    if (start >= 0 && end >= 0) {
      return { ids: cueIds.slice(Math.min(start, end), Math.max(start, end) + 1), anchor: anchorId };
    }
  }
  if (toggle) {
    return {
      ids: selectedIds.includes(clickedId)
        ? selectedIds.filter((id) => id !== clickedId)
        : [...selectedIds, clickedId],
      anchor: clickedId,
    };
  }
  return { ids: [clickedId], anchor: clickedId };
}

export function cueScrollOffset(rowTop: number, rowBottom: number, visibleTop: number, visibleBottom: number): number {
  if (rowTop < visibleTop) return rowTop - visibleTop;
  if (rowBottom > visibleBottom) return Math.min(rowTop - visibleTop, rowBottom - visibleBottom);
  return 0;
}
