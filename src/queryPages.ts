export async function fetchLoadedPrefix<T>(
  loadedCount: number,
  pageSize: number,
  query: (offset: number, limit: number) => Promise<{ items: T[]; total: number }>,
  isCurrent = () => true,
) {
  const limit = Math.min(Math.max(loadedCount, pageSize), 500);
  const items: T[] = [];
  let total = 0;

  for (let offset = 0; offset < loadedCount && isCurrent(); offset += limit) {
    const pageLimit = Math.min(limit, loadedCount - offset);
    const page = await query(offset, pageLimit);
    total = page.total;
    items.push(...page.items);
    if (page.items.length < pageLimit) break;
  }

  return { items, total };
}
