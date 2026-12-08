import { create } from "zustand";
import { soundEngine } from "../lib/sound";
import { api } from "../lib/tauri";
import type {
  ActiveTab,
  ConnectedAccount,
  GameRecord,
  InstallFilter,
  RunningGameStatus,
  ScanCandidate,
  ScanSummary,
  SecretStatus,
  SortBy,
  SourceFilter,
  UpdateGameInput,
  UpdateInfo,
  UpdateProgress,
  WindowBehaviorSettings,
} from "../types/game";

function loadStoredBool(key: string, fallback: boolean): boolean {
  try {
    const raw = localStorage.getItem(key);
    if (raw === "true") return true;
    if (raw === "false") return false;
  } catch {
    // ignore
  }
  return fallback;
}

const initialSound = loadStoredBool("gl_sound_enabled", true);
const initialTypingSound = loadStoredBool("gl_typing_sound_enabled", true);
soundEngine.enabled = initialSound;
soundEngine.typingEnabled = initialTypingSound;

interface LauncherStore {
  games: GameRecord[];
  candidates: ScanCandidate[];
  accounts: ConnectedAccount[];
  secretStatus: SecretStatus | null;
  drives: string[];
  runningGame: RunningGameStatus | null;
  dismissedCount: number;
  windowSettings: WindowBehaviorSettings;

  soundEnabled: boolean;
  typingSoundEnabled: boolean;

  activeTab: ActiveTab;
  selectedGameId: string | null;
  hoveredGameId: string | null;
  searchQuery: string;
  installFilter: InstallFilter;
  sourceFilter: SourceFilter;
  sortBy: SortBy;

  isLoading: boolean;
  isScanning: boolean;
  isEnriching: boolean;
  lastScanSummary: ScanSummary | null;
  toast: { kind: "info" | "success" | "error"; message: string } | null;

  updateInfo: UpdateInfo | null;
  updateModalOpen: boolean;
  isCheckingUpdate: boolean;
  isInstallingUpdate: boolean;
  updateProgress: UpdateProgress | null;

  toggleSound: () => void;
  toggleTypingSound: () => void;
  updateWindowSettings: (patch: Partial<WindowBehaviorSettings>) => Promise<void>;
  setActiveTab: (tab: ActiveTab) => void;
  setUpdateModalOpen: (open: boolean) => void;
  selectGame: (id: string | null) => void;
  setHoveredGameId: (id: string | null) => void;
  setSearchQuery: (q: string) => void;
  setInstallFilter: (f: InstallFilter) => void;
  setSourceFilter: (f: SourceFilter) => void;
  setSortBy: (s: SortBy) => void;
  setRunningGame: (r: RunningGameStatus | null) => void;
  setUpdateProgress: (p: UpdateProgress | null) => void;
  upsertLocalGame: (game: GameRecord) => void;
  showToast: (kind: "info" | "success" | "error", message: string) => void;
  clearToast: () => void;

  bootstrap: () => Promise<void>;
  quickSyncLibrary: () => Promise<void>;
  checkForUpdates: (silent?: boolean) => Promise<UpdateInfo | null>;
  installUpdate: () => Promise<void>;
  refreshGames: () => Promise<void>;
  refreshCandidates: () => Promise<void>;
  refreshAccounts: () => Promise<void>;
  runScan: (includeThirdParty: boolean, selectedDrives?: string[]) => Promise<ScanSummary | null>;
  approveCandidate: (candidateId: string, customTitle?: string) => Promise<void>;
  ignoreCandidate: (candidateId: string) => Promise<void>;
  updateGame: (input: UpdateGameInput) => Promise<void>;
  toggleFavorite: (gameId: string) => Promise<void>;
  deleteGame: (gameId: string) => Promise<void>;
  restoreDismissedGames: () => Promise<void>;
  enrichSingleGame: (gameId: string) => Promise<void>;
  enrichAllMissing: (forceArtwork?: boolean) => Promise<void>;
  launchGame: (gameId: string) => Promise<void>;
  openStorePage: (gameId: string) => Promise<void>;
  syncPlatformPlaytimes: () => Promise<void>;
  stopTracking: () => Promise<void>;
}

export const useLauncherStore = create<LauncherStore>((set, get) => ({
  games: [],
  candidates: [],
  accounts: [],
  secretStatus: null,
  drives: [],
  runningGame: null,
  dismissedCount: 0,
  windowSettings: {
    closeAction: "exit",
    minimizeToTray: false,
  },

  soundEnabled: initialSound,
  typingSoundEnabled: initialTypingSound,

  activeTab: "library",
  selectedGameId: null,
  hoveredGameId: null,
  searchQuery: "",
  installFilter: "all",
  sourceFilter: "all",
  sortBy: "title",

  isLoading: false,
  isScanning: false,
  isEnriching: false,
  lastScanSummary: null,
  toast: null,

  updateInfo: null,
  updateModalOpen: false,
  isCheckingUpdate: false,
  isInstallingUpdate: false,
  updateProgress: null,

  toggleSound: () => {
    const next = !get().soundEnabled;
    soundEngine.enabled = next;
    try {
      localStorage.setItem("gl_sound_enabled", String(next));
    } catch {
      // ignore
    }
    set({ soundEnabled: next });
    if (next) soundEngine.playClick();
  },

  toggleTypingSound: () => {
    const next = !get().typingSoundEnabled;
    soundEngine.typingEnabled = next;
    try {
      localStorage.setItem("gl_typing_sound_enabled", String(next));
    } catch {
      // ignore
    }
    set({ typingSoundEnabled: next });
    if (next) soundEngine.playKeyType("a");
  },

  updateWindowSettings: async (patch) => {
    const prev = get().windowSettings;
    const next: WindowBehaviorSettings = { ...prev, ...patch };
    set({ windowSettings: next });
    try {
      const saved = await api.saveWindowBehaviorSettings(next);
      set({ windowSettings: saved });
      get().showToast("success", "Pencere ve sistem tepsisi ayarı kaydedildi.");
    } catch (err) {
      set({ windowSettings: prev });
      get().showToast("error", `Ayar kaydedilemedi: ${String(err)}`);
    }
  },

  setActiveTab: (activeTab) => set({ activeTab }),
  setUpdateModalOpen: (updateModalOpen) => set({ updateModalOpen }),
  selectGame: (selectedGameId) => set({ selectedGameId, activeTab: "library" }),
  setHoveredGameId: (hoveredGameId) => set({ hoveredGameId }),
  setSearchQuery: (searchQuery) => set({ searchQuery }),
  setInstallFilter: (installFilter) => set({ installFilter }),
  setSourceFilter: (sourceFilter) => set({ sourceFilter }),
  setSortBy: (sortBy) => set({ sortBy }),
  setRunningGame: (runningGame) => set({ runningGame }),
  setUpdateProgress: (updateProgress) => set({ updateProgress }),
  upsertLocalGame: (updated) =>
    set((s) => ({
      games: s.games.some((g) => g.id === updated.id)
        ? s.games.map((g) => (g.id === updated.id ? updated : g))
        : [...s.games, updated],
    })),

  showToast: (kind, message) => {
    set({ toast: { kind, message } });
    setTimeout(() => {
      if (get().toast?.message === message) {
        set({ toast: null });
      }
    }, 4500);
  },
  clearToast: () => set({ toast: null }),

  bootstrap: async () => {
    set({ isLoading: true });
    try {
      // 1. Instant startup directly from local SQLite cache (0 disk walks, 0 network calls!)
      const [
        games,
        candidates,
        accounts,
        secretStatus,
        drives,
        runningGame,
        dismissedCount,
        justUpdatedVer,
        windowSettings,
      ] = await Promise.all([
        api.listGames(false),
        api.listScanCandidates("pending"),
        api.listAccounts(),
        api.getSecretStatus(),
        api.listDrives(),
        api.getRunningGame(),
        api.countDismissedGames().catch(() => 0),
        api.getJustUpdatedVersion().catch(() => null),
        api
          .getWindowBehaviorSettings()
          .catch(() => ({ closeAction: "exit" as const, minimizeToTray: false })),
      ]);
      set({
        games,
        candidates,
        accounts,
        secretStatus,
        drives,
        runningGame,
        dismissedCount,
        windowSettings,
        isLoading: false,
      });

      if (justUpdatedVer) {
        get().showToast(
          "success",
          `GameLauncher v${justUpdatedVer} sürümüne başarıyla güncellendi!`
        );
      }

      // 2. Quiet, lightweight incremental check after UI settles:
      //    - NEVER runs heavy full-PC 3rd-party WalkDir scan on startup
      //    - ONLY adds brand-new games discovered in Steam/Epic/GOG/Xbox/Riot manifests
      //    - ONLY enriches games that have NEVER been cached (`updatedAt === null`)
      window.setTimeout(() => {
        (async () => {
          // Silent background update check via GitHub Releases
          get().checkForUpdates(true).catch(() => {});

          try {
            // Auto-repair legacy Epic hex-ID entries once if still present
            const hasStaleEpic =
              secretStatus.epicConnected &&
              games.some(
                (g) =>
                  g.source === "epic" &&
                  !g.isInstalled &&
                  /^[0-9a-f]{24,}$/i.test(g.title.trim())
              );
            if (hasStaleEpic) {
              await api.connectSyncEpic();
              const syncedGames = await api.listGames(false);
              set({ games: syncedGames });
            }
          } catch {
            // ignore offline errors
          }

          let newlyAddedIds: string[] = [];
          try {
            const delta = await api.quickSyncNewGames();
            newlyAddedIds = delta.newGameIds;
            await api.syncPlatformPlaytimes().catch(() => 0);
            const [freshGames, freshCandidates] = await Promise.all([
              api.listGames(false),
              api.listScanCandidates("pending"),
            ]);
            set({ games: freshGames, candidates: freshCandidates });
            if (delta.addedCount > 0 && delta.uninstalledCount > 0) {
              get().showToast(
                "info",
                `Kütüphane güncellendi: ${delta.addedCount} yeni, ${delta.uninstalledCount} kaldırılan oyun.`
              );
            } else if (delta.addedCount > 0) {
              get().showToast(
                "info",
                `${delta.addedCount} yeni oyun önbelleğe eklendi.`
              );
            } else if (delta.uninstalledCount > 0) {
              get().showToast(
                "info",
                `${delta.uninstalledCount} kaldırılan oyun kütüphaneden güncellendi.`
              );
            }
          } catch {
            // ignore delta errors
          }

          // Enrich ONLY brand-new / uncached games (never re-fetch already-cached titles!)
          try {
            const currentGames = get().games;
            const uncachedNewOrInstalled = currentGames.filter(
              (g) =>
                newlyAddedIds.includes(g.id) ||
                (g.isInstalled && !g.metadata.updatedAt)
            );
            if (uncachedNewOrInstalled.length > 0) {
              set({ isEnriching: true });
              const idsToEnrich = uncachedNewOrInstalled.slice(0, 12).map((g) => g.id);
              await api.enrichMissingMetadata(idsToEnrich.length, false, idsToEnrich);
              await get().refreshGames();
            }
          } catch {
            // ignore background errors
          } finally {
            set({ isEnriching: false });
          }
        })();
      }, 1200);
    } catch (err) {
      set({ isLoading: false });
      get().showToast("error", `Başlatma hatası: ${String(err)}`);
    }
  },

  refreshGames: async () => {
    try {
      const games = await api.listGames(false);
      set({ games });
    } catch (err) {
      get().showToast("error", `Kütüphane yenilenemedi: ${String(err)}`);
    }
  },

  refreshCandidates: async () => {
    try {
      const candidates = await api.listScanCandidates("pending");
      set({ candidates });
    } catch {
      // ignore
    }
  },

  refreshAccounts: async () => {
    try {
      const [accounts, secretStatus] = await Promise.all([
        api.listAccounts(),
        api.getSecretStatus(),
      ]);
      set({ accounts, secretStatus });
    } catch {
      // ignore
    }
  },

  runScan: async (includeThirdParty, selectedDrives) => {
    set({ isScanning: true });
    try {
      const summary = await api.scanLocalGames(includeThirdParty, selectedDrives);
      const [games, candidates] = await Promise.all([
        api.listGames(false),
        api.listScanCandidates("pending"),
      ]);
      set({ games, candidates, lastScanSummary: summary, isScanning: false });
      get().showToast(
        "success",
        `Tarama tamamlandı: Steam ${summary.steamFound}, Epic ${summary.epicFound}, GOG ${summary.gogFound}, Xbox ${summary.xboxFound}, Riot ${summary.riotFound}, Ubisoft ${summary.ubisoftFound ?? 0}, EA ${summary.eaFound ?? 0}, Battle.net ${summary.battlenetFound ?? 0}, 3. Parti ${summary.thirdPartyCandidates}`
      );
      return summary;
    } catch (err) {
      set({ isScanning: false });
      get().showToast("error", `Tarama başarısız: ${String(err)}`);
      return null;
    }
  },

  approveCandidate: async (candidateId, customTitle) => {
    try {
      const added = await api.approveScanCandidate(candidateId, customTitle);
      await Promise.all([get().refreshGames(), get().refreshCandidates()]);
      get().showToast("success", `"${added.title}" kütüphaneye eklendi.`);
      // Enrich cover/HLTB/Metacritic in background
      api.enrichGameMetadata(added.id).then(() => get().refreshGames()).catch(() => {});
    } catch (err) {
      get().showToast("error", `Onay hatası: ${String(err)}`);
    }
  },

  ignoreCandidate: async (candidateId) => {
    try {
      await api.ignoreScanCandidate(candidateId);
      await get().refreshCandidates();
    } catch (err) {
      get().showToast("error", `Yoksayma hatası: ${String(err)}`);
    }
  },

  updateGame: async (input) => {
    try {
      const updated = await api.updateGame(input);
      set((s) => ({
        games: s.games.map((g) => (g.id === updated.id ? updated : g)),
      }));
      get().showToast("success", `"${updated.title}" güncellendi.`);
    } catch (err) {
      get().showToast("error", `Güncelleme hatası: ${String(err)}`);
    }
  },

  toggleFavorite: async (gameId) => {
    const target = get().games.find((g) => g.id === gameId);
    if (!target) return;
    const nextFav = !target.favorite;
    // Optimistic update for instant tactile feedback
    set((s) => ({
      games: s.games.map((g) => (g.id === gameId ? { ...g, favorite: nextFav } : g)),
    }));
    try {
      const updated = await api.updateGame({ id: gameId, favorite: nextFav });
      set((s) => ({
        games: s.games.map((g) => (g.id === updated.id ? updated : g)),
      }));
    } catch (err) {
      // Roll back on failure
      set((s) => ({
        games: s.games.map((g) => (g.id === gameId ? { ...g, favorite: target.favorite } : g)),
      }));
      get().showToast("error", `Favori güncellenemedi: ${String(err)}`);
    }
  },

  deleteGame: async (gameId) => {
    const target = get().games.find((g) => g.id === gameId);
    try {
      await api.deleteGame(gameId);
      const dismissedCount = await api.countDismissedGames().catch(() => get().dismissedCount + 1);
      set((s) => ({
        games: s.games.filter((g) => g.id !== gameId),
        selectedGameId: s.selectedGameId === gameId ? null : s.selectedGameId,
        hoveredGameId: s.hoveredGameId === gameId ? null : s.hoveredGameId,
        dismissedCount,
      }));
      get().showToast(
        "info",
        `"${target?.title ?? "Oyun"}" listeden kalıcı olarak kaldırıldı (taramalarda tekrar eklenmeyecek).`
      );
    } catch (err) {
      get().showToast("error", `Silme hatası: ${String(err)}`);
    }
  },

  restoreDismissedGames: async () => {
    try {
      await api.clearDismissedGames();
      set({ dismissedCount: 0 });
      get().showToast("success", "Kaldırılan oyunlar sıfırlandı. Yeniden taranıyor...");
      await get().runScan(true);
    } catch (err) {
      get().showToast("error", `Geri yükleme hatası: ${String(err)}`);
    }
  },

  enrichSingleGame: async (gameId) => {
    set({ isEnriching: true });
    try {
      const updated = await api.enrichGameMetadata(gameId);
      set((s) => ({
        games: s.games.map((g) => (g.id === updated.id ? updated : g)),
        isEnriching: false,
      }));
      get().showToast("success", `"${updated.title}" görsel, HLTB ve Metacritic verileri güncellendi.`);
    } catch (err) {
      set({ isEnriching: false });
      get().showToast("error", `Veri çekme hatası: ${String(err)}`);
    }
  },

  enrichAllMissing: async (forceArtwork = false) => {
    set({ isEnriching: true });
    try {
      const count = await api.enrichMissingMetadata(forceArtwork ? 1000 : 400, forceArtwork);
      await get().refreshGames();
      set({ isEnriching: false });
      get().showToast(
        "success",
        count > 0
          ? `${count} oyunun kapak, splash art, HowLongToBeat ve Metacritic verileri güncellendi.`
          : "Tüm oyunların verileri zaten güncel."
      );
    } catch (err) {
      set({ isEnriching: false });
      get().showToast("error", `Toplu veri çekme hatası: ${String(err)}`);
    }
  },

  launchGame: async (gameId) => {
    try {
      const status = await api.launchGame(gameId);
      set({ runningGame: status });
      get().showToast("success", `"${status.title}" başlatıldı.`);
    } catch (err) {
      get().showToast("error", String(err));
    }
  },

  openStorePage: async (gameId) => {
    try {
      await api.openGameStorePage(gameId);
      get().showToast("info", "Platform istemcisi / yükleme sayfası açılıyor...");
    } catch (err) {
      get().showToast("error", String(err));
    }
  },

  syncPlatformPlaytimes: async () => {
    try {
      const updated = await api.syncPlatformPlaytimes();
      if (updated > 0) {
        await get().refreshGames();
      }
    } catch {
      // ignore offline errors
    }
  },

  stopTracking: async () => {
    try {
      await api.stopTrackingGame();
      set({ runningGame: null });
      await get().syncPlatformPlaytimes();
      await get().refreshGames();
      get().showToast("info", "Oturum sonlandırıldı.");
    } catch (err) {
      get().showToast("error", String(err));
    }
  },

  quickSyncLibrary: async () => {
    if (get().isScanning) return;
      try {
        const delta = await api.quickSyncNewGames();
        if (delta.addedCount > 0 || delta.uninstalledCount > 0) {
          const [freshGames, freshCandidates] = await Promise.all([
            api.listGames(false),
            api.listScanCandidates("pending"),
          ]);
          const selectedId = get().selectedGameId;
          const stillExists = selectedId
            ? freshGames.some((g) => g.id === selectedId)
            : true;
          set({
            games: freshGames,
            candidates: freshCandidates,
            selectedGameId: stillExists ? selectedId : null,
          });
          if (delta.addedCount > 0 && delta.uninstalledCount > 0) {
            get().showToast(
              "info",
              `Kütüphane güncellendi: ${delta.addedCount} yeni, ${delta.uninstalledCount} kaldırılan oyun.`
            );
          } else if (delta.addedCount > 0) {
            get().showToast(
              "info",
              `${delta.addedCount} yeni oyun algılandı.`
            );
          } else if (delta.uninstalledCount > 0) {
            get().showToast(
              "info",
              `${delta.uninstalledCount} kaldırılan oyun listeden güncellendi.`
            );
          }
          if (delta.newGameIds.length > 0) {
            try {
              await api.enrichMissingMetadata(
                delta.newGameIds.length,
                false,
                delta.newGameIds
              );
              await get().refreshGames();
            } catch {
              // ignore
            }
          }
        }
      } catch {
        // ignore silent focus sync errors
      }
    },

    checkForUpdates: async (silent = false) => {
    set({ isCheckingUpdate: true });
    try {
      const info = await api.checkForUpdates();
      set({ updateInfo: info, isCheckingUpdate: false });
      if (!silent) {
        if (info.updateAvailable) {
          get().showToast("info", `Yeni sürüm mevcut: v${info.latestVersion}`);
        } else {
          get().showToast("success", `GameLauncher güncel (v${info.currentVersion}).`);
        }
      }
      return info;
    } catch (err) {
      set({ isCheckingUpdate: false });
      if (!silent) {
        get().showToast("error", `Güncelleme kontrolü başarısız: ${String(err)}`);
      }
      return null;
    }
  },

  installUpdate: async () => {
    const info = get().updateInfo;
    const hasBinary = Boolean(info?.binaryUrl && info?.binaryName);
    const hasInstaller = Boolean(info?.installerUrl && info?.installerName);
    if (!info || (!hasBinary && !hasInstaller)) {
      get().showToast("error", "İndirilebilir güncelleme paketi bulunamadı.");
      return;
    }
    set({
      isInstallingUpdate: true,
      updateProgress: { downloadedBytes: 0, totalBytes: 0, percent: 0, stage: "downloading" },
    });
    try {
      await api.installAppUpdate({
        installerUrl: info.installerUrl ?? info.binaryUrl!,
        installerName: info.installerName ?? info.binaryName!,
        checksumUrl: info.checksumUrl,
        binaryUrl: info.binaryUrl,
        binaryName: info.binaryName,
        latestVersion: info.latestVersion,
      });
    } catch (err) {
      set({ isInstallingUpdate: false, updateProgress: null });
      get().showToast("error", `Güncelleme hatası: ${String(err)}`);
    }
  },
}));
