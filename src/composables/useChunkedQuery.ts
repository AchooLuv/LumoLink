import { computed, ref, type Ref } from "vue";
import { api, type Item, type QueryParams, type Scope } from "../api";
import { fetchLoadedPrefix } from "../queryPages";

export function useChunkedQuery(
  scope: Scope,
  rootIds: Ref<number[] | null>,
  sort: Ref<string>,
  search: Ref<string>,
  pageSize = 200,
) {
  const items = ref<Item[]>([]);
  const total = ref(0);
  const loading = ref(false);
  const loadedOnce = ref(false);
  const hasMore = computed(() => items.value.length < total.value);
  let seq = 0;

  function params(offset: number, limit: number): QueryParams {
    return {
      scope,
      rootIds: rootIds.value && rootIds.value.length ? rootIds.value : null,
      sort: sort.value,
      search: search.value.trim() || undefined,
      offset,
      limit,
    };
  }

  async function loadFirst() {
    const my = ++seq;
    loading.value = true;
    try {
      const res = await api.queryItems(params(0, pageSize));
      if (my !== seq) return;
      items.value = res.items;
      total.value = res.total;
      loadedOnce.value = true;
    } catch (e) {
      console.error(e);
      if (my === seq) loadedOnce.value = true;
    } finally {
      if (my === seq) loading.value = false;
    }
  }

  async function loadMore() {
    if (loading.value || !hasMore.value) return;
    const my = seq;
    loading.value = true;
    try {
      const res = await api.queryItems(params(items.value.length, pageSize));
      if (my !== seq) return;
      items.value = items.value.concat(res.items);
      total.value = res.total;
    } catch (e) {
      console.error(e);
    } finally {
      if (my === seq) loading.value = false;
    }
  }

  async function refreshLoaded() {
    if (!loadedOnce.value) return;
    if (items.value.length === 0) {
      await loadFirst();
      return;
    }
    const my = ++seq;
    const loadedCount = items.value.length;
    loading.value = true;
    try {
      const refreshed = await fetchLoadedPrefix(loadedCount, pageSize, (offset, limit) =>
        api.queryItems(params(offset, limit)),
      );
      if (my !== seq) return;
      items.value = refreshed.items;
      total.value = refreshed.total;
    } catch (e) {
      console.error(e);
    } finally {
      if (my === seq) loading.value = false;
    }
  }

  return { items, total, loading, loadedOnce, hasMore, loadFirst, loadMore, refreshLoaded };
}
