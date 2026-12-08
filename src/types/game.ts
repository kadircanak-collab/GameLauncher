export type GameSource =
  | "steam"
  | "epic"
  | "gog"
  | "xbox"
  | "riot"
  | "ubisoft"
  | "ea"
  | "battlenet"
  | "bsg"
  | "itch"
  | "custom";

export interface GameMetadata {
  steamgriddbId: number | null;
  igdbId: number | null;
  coverUrl: string | null;
  coverLocalPath: string | null;
  heroUrl: string | null;
  heroLocalPath: string | null;
  logoUrl: string | null;
  logoLocalPath: string | null;
  metacriticScore: number | null;
  metacriticUrl: string | null;
  hltbMainHours: number | null;
  hltbExtraHours: number | null;
  hltbCompletionistHours: number | null;
  summary: string | null;
  genres: string[];
  releaseDate: string | null;
  developer: string | null;
  estimatedSizeBytes: number | null;
  artworkLocked?: boolean;
  updatedAt: string | null;
}

export interface ArtworkOption {
  id: string;
  title: string;
  source: string;
  releaseYear: number | null;
  coverUrl: string | null;
  heroUrl: string | null;
  logoUrl: string | null;
  steamAppid: string | null;
}

export interface GameRecord {
  id: string;
  title: string;
  normalizedTitle: string;
  source: GameSource | string;
  externalId: string | null;
  installPath: string | null;
  executablePath: string | null;
  launchUri: string | null;
  isInstalled: boolean;
  diskSizeBytes: number | null;
  playtimeSeconds: number;
  lastPlayedAt: string | null;
  addedAt: string;
  favorite: boolean;
  hidden: boolean;
  notes: string | null;
  metadata: GameMetadata;
}

export interface UpdateGameInput {
  id: string;
  title?: string;
  installPath?: string;
  executablePath?: string;
  launchUri?: string;
  favorite?: boolean;
  hidden?: boolean;
  notes?: string;
  playtimeSeconds?: number;
  coverUrl?: string;
  heroUrl?: string;
  logoUrl?: string;
  metacriticScore?: number;
  hltbMainHours?: number;
  hltbExtraHours?: number;
  hltbCompletionistHours?: number;
  summary?: string;
}

export interface ScanCandidate {
  id: string;
  detectedTitle: string;
  folderPath: string;
  executablePath: string;
  engineHint: string;
  signals: string[];
  confidenceScore: number;
  diskSizeBytes: number;
  status: "pending" | "approved" | "ignored" | string;
}

export interface ConnectedAccount {
  provider: "steam" | "epic" | "gog" | "xbox" | "ea" | "ubisoft" | "battlenet" | "itch" | string;
  accountId: string;
  displayName: string;
  avatarUrl: string | null;
  connectedAt: string;
  lastSyncedAt: string | null;
}

export interface PlaySession {
  id: string;
  gameId: string;
  startedAt: string;
  endedAt: string;
  durationSeconds: number;
}

export interface ScanSummary {
  steamFound: number;
  epicFound: number;
  gogFound: number;
  xboxFound: number;
  riotFound: number;
  ubisoftFound: number;
  eaFound: number;
  battlenetFound: number;
  bsgFound?: number;
  thirdPartyCandidates: number;
  totalGames: number;
  drivesScanned: string[];
}

export interface QuickSyncResult {
  addedCount: number;
  uninstalledCount: number;
  totalGames: number;
  newGameIds: string[];
}

export interface SyncSummary {
  provider: string;
  gamesFetched: number;
  gamesAdded: number;
  gamesUpdated: number;
}

export interface SecretStatus {
  steamApiKey: boolean;
  steamId: string | null;
  steamgriddbApiKey: boolean;
  igdbClientId: boolean;
  igdbClientSecret: boolean;
  epicConnected: boolean;
  gogConnected: boolean;
  xboxConnected: boolean;
  eaConnected: boolean;
  itchConnected: boolean;
}

export interface RunningGameStatus {
  gameId: string;
  title: string;
  startedAt: string;
  elapsedSeconds: number;
}

export interface UpdateInfo {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseUrl: string;
  releaseNotes: string;
  installerName: string | null;
  installerUrl: string | null;
  installerSizeBytes: number | null;
  binaryName: string | null;
  binaryUrl: string | null;
  binarySizeBytes: number | null;
  supportsInPlace: boolean;
  checksumUrl: string | null;
  publishedAt: string | null;
}

export interface UpdateProgress {
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  stage: "downloading" | "verifying" | "applying" | "launching" | string;
}

export type CloseAction = "tray" | "exit";

export interface WindowBehaviorSettings {
  closeAction: CloseAction;
  minimizeToTray: boolean;
}

export type ActiveTab = "library" | "scanner" | "settings";
export type InstallFilter = "all" | "installed" | "uninstalled" | "favorites";
export type SourceFilter = "all" | GameSource;
export type SortBy = "title" | "playtime" | "metacritic" | "size" | "lastPlayed";
