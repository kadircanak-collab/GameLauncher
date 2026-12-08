import { invoke } from "@tauri-apps/api/core";
import type {
  ArtworkOption,
  ConnectedAccount,
  GameRecord,
  PlaySession,
  QuickSyncResult,
  RunningGameStatus,
  ScanCandidate,
  ScanSummary,
  SecretStatus,
  SyncSummary,
  UpdateGameInput,
  UpdateInfo,
  WindowBehaviorSettings,
} from "../types/game";

export const api = {
  listGames: (includeHidden = false) =>
    invoke<GameRecord[]>("list_games", { includeHidden }),

  getGame: (gameId: string) =>
    invoke<GameRecord | null>("get_game", { gameId }),

  addCustomGame: (title: string, executablePath: string, installPath?: string) =>
    invoke<GameRecord>("add_custom_game", { title, executablePath, installPath }),

  updateGame: (input: UpdateGameInput) =>
    invoke<GameRecord>("update_game", { input }),

  deleteGame: (gameId: string) =>
    invoke<void>("delete_game", { gameId }),

  clearDismissedGames: () => invoke<number>("clear_dismissed_games"),

  countDismissedGames: () => invoke<number>("count_dismissed_games"),

  listDrives: () => invoke<string[]>("list_drives"),

  scanLocalGames: (includeThirdParty: boolean, selectedDrives?: string[]) =>
    invoke<ScanSummary>("scan_local_games", { includeThirdParty, selectedDrives }),

  quickSyncNewGames: () => invoke<QuickSyncResult>("quick_sync_new_games"),

  listScanCandidates: (statusFilter?: string) =>
    invoke<ScanCandidate[]>("list_scan_candidates", { statusFilter }),

  approveScanCandidate: (candidateId: string, customTitle?: string) =>
    invoke<GameRecord>("approve_scan_candidate", { candidateId, customTitle }),

  ignoreScanCandidate: (candidateId: string) =>
    invoke<void>("ignore_scan_candidate", { candidateId }),

  launchGame: (gameId: string) =>
    invoke<RunningGameStatus>("launch_game", { gameId }),

  openGameStorePage: (gameId: string) =>
    invoke<void>("open_game_store_page", { gameId }),

  syncPlatformPlaytimes: () =>
    invoke<number>("sync_platform_playtimes"),

  stopTrackingGame: () => invoke<void>("stop_tracking_game"),

  getRunningGame: () => invoke<RunningGameStatus | null>("get_running_game"),

  listPlaySessions: (gameId: string) =>
    invoke<PlaySession[]>("list_play_sessions", { gameId }),

  openGameFolder: (gameId: string) =>
    invoke<void>("open_game_folder", { gameId }),

  recalculateDiskSize: (gameId: string) =>
    invoke<number>("recalculate_disk_size", { gameId }),

  enrichGameMetadata: (gameId: string) =>
    invoke<GameRecord>("enrich_game_metadata", { gameId }),

  searchGameArtwork: (query: string, yearHint?: number | null) =>
    invoke<ArtworkOption[]>("search_game_artwork", {
      query,
      yearHint: yearHint ?? null,
    }),

  applyGameArtwork: (params: {
    gameId: string;
    coverUrl?: string | null;
    heroUrl?: string | null;
    logoUrl?: string | null;
    coverFilePath?: string | null;
    heroFilePath?: string | null;
    lock?: boolean;
  }) =>
    invoke<GameRecord>("apply_game_artwork", {
      gameId: params.gameId,
      coverUrl: params.coverUrl ?? null,
      heroUrl: params.heroUrl ?? null,
      logoUrl: params.logoUrl ?? null,
      coverFilePath: params.coverFilePath ?? null,
      heroFilePath: params.heroFilePath ?? null,
      lock: params.lock ?? true,
    }),

  unlockAndRefreshArtwork: (gameId: string) =>
    invoke<GameRecord>("unlock_and_refresh_artwork", { gameId }),

  enrichMissingMetadata: (limit = 20, forceArtwork = false, onlyIds?: string[]) =>
    invoke<number>("enrich_missing_metadata", {
      limit,
      forceArtwork,
      onlyIds: onlyIds ?? null,
    }),

  getSecretStatus: () => invoke<SecretStatus>("get_secret_status"),

  saveApiKeys: (params: {
    steamgriddbApiKey?: string;
    igdbClientId?: string;
    igdbClientSecret?: string;
  }) => invoke<void>("save_api_keys", params),

  listAccounts: () => invoke<ConnectedAccount[]>("list_accounts"),

  disconnectAccount: (provider: string) =>
    invoke<void>("disconnect_account", { provider }),

  loginSteamOpenId: () => invoke<SyncSummary>("login_steam_openid"),

  connectSyncSteam: (apiKey?: string, steamId?: string) =>
    invoke<SyncSummary>("connect_sync_steam", { apiKey, steamId }),

  loginEpicOAuth: () => invoke<SyncSummary>("login_epic_oauth"),

  getEpicAuthUrl: () => invoke<string>("get_epic_auth_url"),

  connectSyncEpic: (authorizationCode?: string) =>
    invoke<SyncSummary>("connect_sync_epic", { authorizationCode }),

  loginGogOAuth: () => invoke<SyncSummary>("login_gog_oauth"),

  getGogAuthUrl: () => invoke<string>("get_gog_auth_url"),

  connectSyncGog: (codeOrUrl?: string) =>
    invoke<SyncSummary>("connect_sync_gog", { codeOrUrl }),

  loginXboxOAuth: () => invoke<SyncSummary>("login_xbox_oauth"),

  connectSyncXbox: (authorizationCode?: string) =>
    invoke<SyncSummary>("connect_sync_xbox", { authorizationCode }),

  loginEaOAuth: () => invoke<SyncSummary>("login_ea_oauth"),

  connectSyncEa: (accessToken?: string) =>
    invoke<SyncSummary>("connect_sync_ea", { accessToken }),

  connectSyncUbisoft: () => invoke<SyncSummary>("connect_sync_ubisoft"),

  loginBattlenetOAuth: () => invoke<SyncSummary>("login_battlenet_oauth"),

  connectSyncItch: (apiKey?: string) =>
    invoke<SyncSummary>("connect_sync_itch", { apiKey }),

  checkForUpdates: () => invoke<UpdateInfo>("check_for_updates"),

  getJustUpdatedVersion: () => invoke<string | null>("get_just_updated_version"),

  getWindowBehaviorSettings: () =>
    invoke<WindowBehaviorSettings>("get_window_behavior_settings"),

  saveWindowBehaviorSettings: (settings: WindowBehaviorSettings) =>
    invoke<WindowBehaviorSettings>("save_window_behavior_settings", { settings }),

  installAppUpdate: (params: {
    installerUrl: string;
    installerName: string;
    checksumUrl?: string | null;
    binaryUrl?: string | null;
    binaryName?: string | null;
    latestVersion?: string | null;
  }) =>
    invoke<void>("install_app_update", {
      installerUrl: params.installerUrl,
      installerName: params.installerName,
      checksumUrl: params.checksumUrl ?? null,
      binaryUrl: params.binaryUrl ?? null,
      binaryName: params.binaryName ?? null,
      latestVersion: params.latestVersion ?? null,
    }),
};
