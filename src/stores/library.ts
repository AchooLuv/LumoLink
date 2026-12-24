import { defineStore } from "pinia";
import { api, type AppInfo, type Root, type Scope } from "../api";

export const useLibraryStore = defineStore("library", {
  state: () => ({
    info: null as AppInfo | null,
    imageRoots: [] as Root[],
    videoRoots: [] as Root[],
    scanning: {} as Record<number, { done: number; scope: Scope }>,
    scanTick: 0,
    probeTick: 0,
    defaultDepth: 5,
    ready: false,
  }),
  actions: {
    roots(scope: Scope): Root[] {
      return scope === "image" ? this.imageRoots : this.videoRoots;
    },
    async refreshRoots() {
      const [a, b] = await Promise.all([api.listRoots("image"), api.listRoots("video")]);
      this.imageRoots = a;
      this.videoRoots = b;
    },
    async addRoot(scope: Scope, path: string) {
      const r = await api.addRoot(scope, path, this.defaultDepth);
      await this.refreshRoots();
      return r;
    },
    async removeRoot(id: number) {
      await api.removeRoot(id);
      await this.refreshRoots();
    },
    async updateDepth(id: number, depth: number) {
      await api.updateRootDepth(id, depth);
      await this.refreshRoots();
    },
    async rescanRoot(id: number) {
      await api.rescanRoot(id);
    },
  },
});
