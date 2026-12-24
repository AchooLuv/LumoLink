import { defineStore } from "pinia";
import { api, type Recipe } from "../api";

const FAV_KEY = "lumo.recipe.favorites";

function loadFavorites(): string[] {
  try {
    const raw = localStorage.getItem(FAV_KEY);
    return raw ? (JSON.parse(raw) as string[]) : [];
  } catch {
    return [];
  }
}

export const useRecipeStore = defineStore("recipes", {
  state: () => ({
    list: [] as Recipe[],
    loading: false,
    loaded: false,
    error: "",
    favorites: loadFavorites(),
  }),
  actions: {
    async load(refresh = false) {
      if (this.loading) return;
      if (this.loaded && !refresh) return;
      this.loading = true;
      this.error = "";
      try {
        const list = await api.listRecipes(refresh);
        this.list = list;
        this.loaded = true;
      } catch (e) {
        this.error = String(e);
      } finally {
        this.loading = false;
      }
    },
    toggleFavorite(id: string) {
      const i = this.favorites.indexOf(id);
      if (i >= 0) this.favorites.splice(i, 1);
      else this.favorites.push(id);
      localStorage.setItem(FAV_KEY, JSON.stringify(this.favorites));
    },
  },
});
