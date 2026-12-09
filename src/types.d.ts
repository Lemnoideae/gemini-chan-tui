export type VisibilityOverride = 'auto' | 'shown' | 'hidden';
export interface HookHintConversation {
  event: string;
  tool: string | null;
  phase: string | null;
  category: string | null;
  updatedAt: number;
  fullyIdle: boolean | null;
  backgroundTasksActive: boolean;
  backgroundStartedAt: number | null;
  tasksDirHint: string | null;
}
export interface HookHintFile {
  version: number;
  activeConversationId: string;
  updatedAt: number;
  conversations: Record<string, HookHintConversation>;
}
export interface OverlayPosition { marginX: number; marginY: number; }
export type OverlayShadow = 'off' | 'soft' | 'medium' | 'strong';
export type RingDisplayMode = 'always' | 'click' | 'hidden';
export interface OverlayConfig {
  ctxPos?: OverlayPosition | null;
  quotaPos?: OverlayPosition | null;
  ctxReadout?: 'percent' | 'tokens';
  ctxRingDisplay?: RingDisplayMode;
  quotaRingDisplay?: RingDisplayMode;
  layer?: 'top' | 'overlay';
  anchor?: 'bottom-right' | 'bottom-left' | 'top-right' | 'top-left';
  marginX?: number; marginY?: number; scale?: number; size?: number;
  showCharacter?: boolean; showBubble?: boolean; showCtx?: boolean; showQuota?: boolean; alwaysShow?: boolean;
  shadow?: OverlayShadow;
}
export type RendererKind = 'kitty' | 'halfblock';
export type ScaleMode = 'auto' | '1x' | '2x' | '3x' | '4x' | '5x' | '6x';
export type TransitionMode = 'loop-end' | 'immediate';
export type SleepVariant = 'nap' | 'doze';
export type IdleTimeSlot = 'midnight' | 'dawn' | 'morning' | 'forenoon' | 'noon' | 'lunch' | 'afternoon' | 'evening' | 'night';
export type CropKind = 'wide' | 'square';
export type SupportedLang = 'ko' | 'en' | 'ja' | 'zh' | 'zh-TW';
export type PluginLang = 'en' | 'ja' | 'zh' | 'zh-TW';

export type WorkPhase =
  | 'thinking'
  | 'coding'
  | 'notes'
  | 'running'
  | 'wrench'
  | 'reading'
  | 'searching'
  | 'sweat'
  | 'holo_desk'
  | 'holo_panels';

export type TuiActionName =
  | 'toggle_renderer'
  | 'toggle_visibility'
  | 'pet'
  | 'poke'
  | 'feed'
  | 'pin_next'
  | 'pin_prev'
  | 'open_pose_picker'
  | 'auto'
  | 'edit_name'
  | 'cycle_language'
  | 'cycle_skin'
  | 'cycle_scale'
  | 'scale_up'
  | 'scale_down'
  | 'toggle_mouse'
  | 'set_scale_auto'
  | 'set_scale_1x'
  | 'set_scale_2x'
  | 'set_scale_3x'
  | 'set_scale_4x'
  | 'set_scale_5x'
  | 'set_scale_6x'
  | 'toggle_bubbles'
  | 'cycle_quota_pool'
  | 'refresh_quota'
  | 'cycle_toy'
  | 'play_toy'
  | 'toggle_help'
  | 'quit';

export type MouseButton = 'left' | 'middle' | 'right' | 'wheel_up' | 'wheel_down';
export type MouseEventKind = 'press' | 'release' | 'wheel' | 'drag';
export interface MouseInputEvent {
  type: 'mouse';
  button: MouseButton;
  kind: MouseEventKind;
  col: number;
  row: number;
  shift: boolean;
  alt: boolean;
  ctrl: boolean;
}
export interface SelectionRange {
  startCol: number;
  startRow: number;
  endCol: number;
  endRow: number;
}
export type MouseZone = 'header' | 'bubble' | 'sprite' | 'metrics' | 'footer' | 'none';
export type MouseGestureState =
  | { phase: 'idle' }
  | { phase: 'pending'; zone: MouseZone; startCol: number; startRow: number }
  | { phase: 'grabbing'; anchor: { col: number; row: number } }
  | { phase: 'selecting'; startCol: number; startRow: number; endCol: number; endRow: number };
export type MouseGestureOutput =
  | { type: 'click' | 'passthrough'; event: MouseInputEvent }
  | { type: 'grab_start' | 'grab_move'; col: number; row: number }
  | { type: 'grab_end'; col?: number; row?: number }
  | { type: 'select_start' | 'select_move' | 'select_end'; startCol: number; startRow: number; endCol: number; endRow: number }
  | { type: 'select_cancel' };

export interface HeaderHitRegion {
  id: 'toy' | 'mode' | 'renderer' | 'scale' | 'language';
  startCol: number;
  endCol: number;
}
export type BubbleStyle = string;
export type ToyKind = 'feather' | 'yarn';

export interface ToyState {
  kind: ToyKind | null;
  playing: boolean;
  cooldownRemainingMs: number;
}

export type PosePickerMode = 'normal' | 'insert';
export type OneShotPlayMode = 'once' | 'loop';

export interface PosePickerEntry {
  kind: 'auto' | 'pose';
  id: string;
  icon: string;
  label: string;
  oneShot: boolean;
}

export interface PosePickerState {
  active: boolean;
  mode: PosePickerMode;
  query: string;
  cursor: number;
  selectedIndex: number;
  scrollOffset: number;
  oneShotMode: OneShotPlayMode;
}

export type PosePickerEvent =
  | { type: 'quit' }
  | { type: 'escape' }
  | { type: 'confirm' }
  | { type: 'select_index'; index: number; confirm?: boolean }
  | { type: 'move'; dir: 'up' | 'down' | 'left' | 'right' }
  | { type: 'cursor'; dir: 'left' | 'right' }
  | { type: 'page'; dir: 'up' | 'down' }
  | { type: 'jump'; target: 'top' | 'bottom' }
  | { type: 'enter_insert'; position: 'before' | 'after' | 'start' | 'end' }
  | { type: 'toggle_oneshot_mode' }
  | { type: 'clear_query' }
  | { type: 'backspace' }
  | { type: 'delete' }
  | { type: 'insert'; text: string };

export interface PoseSelectionOptions { mode?: OneShotPlayMode; }
export interface PoseSelectionResult { auto?: boolean; pinned?: string; oneShot?: string; mode?: OneShotPlayMode; }

export type TextEditEvent =
  | { type: 'quit' }
  | { type: 'cancel' }
  | { type: 'confirm' }
  | { type: 'clear' }
  | { type: 'backspace' }
  | { type: 'insert'; text: string };

export interface KittyErrorEvent {
  imageId: number | null;
  message: string;
}

export interface CompanionPaths {
  pluginDir: string;
  runtimeDir: string;
  skinPacksDir: string;
  hookStatePath: string;
  hookHintPath: string;
  overlayConfigPath: string;
  overlayPidPath: string;
  quotaSnapshotPath: string;
  routineGreetingsPath: string;
  telemetryPath: string;
  tuiConfigPath: string;
  customQuotesPath: string;
  frameCacheDir: string;
}

export interface ActionDef {
  id: string;
  label?: string;
  icon?: string;
  oneShot?: boolean;
  idleAmbient?: boolean;
  group?: string;
  video?: boolean;
  bubbleStyle?: string;
  playbackRate?: number;
  frameMs?: number;
  frames?: string[];
}

export interface FrameManifest {
  version: number;
  fps: number;
  width: number;
  height: number;
  crop?: { x: number; y: number; w: number; h: number };
  sourceMtimeMs?: number;
  sourceSize?: number;
  frames: string[];
}

export interface ResolvedActionFrames {
  paths: string[];
  frameMs: number;
  source: 'webm-cache' | 'static-png';
  width: number;
  height: number;
  cropKind: CropKind;
}

export interface ExtractFrameResult {
  id: string;
  status: 'extracted' | 'cached' | 'missing-webm';
  frames: number;
}

export interface DecodedPng {
  width: number;
  height: number;
  data: Uint8Array;
}

export interface SpriteAnchor { col: number; row: number; }
export interface SpritePlacement {
  srcCropW: number;
  srcX: number;
  srcY: number;
  srcW: number;
  srcH: number;
  imgRows: number;
  imgCols: number;
  topRow: number;
  leftCol: number;
  clamped: boolean;
  clipped: boolean;
}

export interface PoseLayout {
  anchor?: SpriteAnchor | null;
  align: 'center' | 'right';
  clipRightRatio: number;
  scale?: ScaleMode;
  srcWidth?: number;
  srcHeight?: number;
}

export interface KittyBox {
  row: number;
  col: number;
  cols: number;
  rows: number;
}

export interface KittyRenderResult {
  sequence: string;
  imgCols: number;
  imgRows: number;
  topRow: number;
  leftCol: number;
}

export interface KittyRenderOptions {
  forcePlace?: boolean;
  layout?: PoseLayout | null;
}

export interface KittyRenderer {
  preloadFrame(framePath: string, options?: { pin?: boolean }): string;
  isCached(framePath: string): boolean;
  renderFrame(framePath: string, box: KittyBox, options?: KittyRenderOptions): KittyRenderResult;
  clearPlacements(): string;
  clearAll(): string;
  resetCache(): string;
  invalidateImageId(targetId: number): boolean;
  shrinkBudget(): string;
  readonly activeId: number | null;
  readonly maxImages: number;
  readonly cachedCount: number;
}

export interface HalfblockRenderer {
  renderFrame(framePath: string, cols: number, rows: number, layout?: PoseLayout | null): string[];
  clearCache(): void;
}

export interface TuiLayout {
  cols: number;
  rows: number;
  showHeader: boolean;
  showBubble: boolean;
  metricsCount: number;
  showFooter: boolean;
  topUsed: number;
  bottomUsed: number;
  spriteRows: number;
  spriteStartRow: number;
}

export interface NameEditState {
  active: boolean;
  draft: string;
}

export interface TerminalInputParser {
  feed(chunk: Buffer | string): { actions: TuiActionName[]; mouseEvents: MouseInputEvent[]; kittyErrors: KittyErrorEvent[] };
  feedText(chunk: Buffer | string): { textEvents: TextEditEvent[]; kittyErrors: KittyErrorEvent[] };
  feedPicker(chunk: Buffer | string, mode?: PosePickerMode): { pickerEvents: PosePickerEvent[]; mouseEvents: MouseInputEvent[]; kittyErrors: KittyErrorEvent[] };
  readonly pendingLength: number;
}

export interface SkinSummary { id: string; name: string; names?: Record<string, string>; }
export interface SkinPack extends SkinSummary {
  actions: Record<string, { video?: string; frames?: string[] }>;
  files: Map<string, { path: string; dev: bigint; ino: bigint }>;
  priority: number;
}
export interface PluginAssetResolverModule {
  discoverSkinPacks(directories: string[], log: (...args: unknown[]) => void): Map<string, SkinPack>;
  resolveActiveSkinId(selection: string, routine: Routine, packs: Map<string, SkinPack>): string;
}
export interface TuiConfig {
  skin: string;
  configVersion: number;
  renderer: RendererKind;
  scale: ScaleMode;
  language: SupportedLang;
  playerName: string;
  petCount: number;
  showBubble: boolean;
  quietBubbles: boolean;
  autoMode: boolean;
  pinned: string | null;
  quotaSelection?: string | null;
  transitionMode?: TransitionMode;
}

export interface BubbleState {
  id: string;
  text: string;
  style: string;
  expiresAt: number;
}

export interface PoseBubbleState {
  workDone?: boolean;
  sleepVariant?: SleepVariant;
  id: string;
  text: string;
  style: string;
  updatedAt: number;
  nextRefreshAt: number;
}

export interface QuotaPoolInfo {
  id: string;
  fraction: number;
  percent: number;
  resetTime: string | null;
  countdown: string | null;
}

export type QuotaTier = 'empty' | 'critical' | 'low' | 'half' | 'normal';
export interface Routine {
  slot: string;
  isNoonWindow: boolean;
  localDateKey: string;
  greetingScene: string | null;
  greetingDateKey: string | null;
}
export interface PluginRoutineModule {
  evaluateRoutine(date?: Date): Routine;
  pickRoutineAmbient(actions: ActionDef[], context: { routine?: Routine; quotaTier?: QuotaTier; lastActionId?: string; nearEdge?: boolean }, random?: () => number): ActionDef | null;
}

export interface QuotaInfo {
  tier?: QuotaTier;
  poolLabel?: string | null;
  available: boolean;
  selected: QuotaPoolInfo | null;
  pools: QuotaPoolInfo[];
  lowQuota: boolean;
  resetTriggered?: boolean;
  source?: 'agy' | 'snapshot' | 'telemetry' | null;
  updatedAt?: number | null;
  stale?: boolean;
  selection?: string | null;
}

export interface PluginQuotaWindow {
  fraction: number;
  resetTime: string | null;
}

export interface PluginQuotaData {
  available: boolean;
  windows?: Record<string, PluginQuotaWindow>;
}

export interface QuotaSnapshotFile {
  quota?: PluginQuotaData | null;
  quotaUpdatedAt?: number | null;
  updatedAt?: number;
}

export interface ContextInfo {
  available: boolean;
  used: number;
  limit: number;
  percent: number;
  usedText: string;
  limitText: string;
  cacheHitPct: number | null;
  modelName?: string | null;
  conversationId?: string | null;
}

export interface TelemetryQuotaEntry {
  disabled?: boolean;
  remaining_fraction?: number;
  reset_time?: string;
  reset_in_seconds?: number;
}

export interface TelemetryContextWindow {
  context_window_size?: number;
  used_percentage?: number;
  total_input_tokens?: number;
  total_output_tokens?: number;
  current_usage?: {
    input_tokens?: number;
    output_tokens?: number;
    cache_read_input_tokens?: number;
    cache_creation_input_tokens?: number;
  };
}

export interface TelemetryPayload {
  updatedAt?: number;
  conversation_id?: string;
  session_id?: string;
  agent_state?: string;
  terminal_width?: number;
  model?: {
    id?: string;
    display_name?: string;
  };
  context_window?: TelemetryContextWindow;
  quota?: Record<string, TelemetryQuotaEntry>;
}

export interface HookBubbleEvent {
  id: string;
  eventId: string;
  turnId?: string | null;
  until: number;
}

export interface HookSessionState {
  conversationId?: string;
  event?: string;
  state?: string;
  resumeState?: string | null;
  tool?: string | null;
  errorTool?: string | null;
  updatedAt?: number;
  until?: number;
  errorUntil?: number;
  recoveryUntil?: number | null;
  eventId?: string;
  turnId?: string | null;
  completedTurnId?: string | null;
  turnStartedAt?: number;
  turnToolCount?: number;
  turnHadError?: boolean;
  bubbleEvents?: HookBubbleEvent[];
}

export interface HookStateFile {
  latestConversationId?: string;
  sessions?: Record<string, HookSessionState>;
}

export interface QuoteBook {
  greetings?: Record<string, string[]>;
  states: Record<string, string[]>;
  ambient: string[];
  pout?: {
    work?: string[];
    idle?: string[];
  };
}

export interface KoQuoteFile {
  greetings?: Record<string, string[]>;
  workDone?: { proud?: string[]; spin?: string[] };
  states: Record<string, string[]>;
  ambient: string[];
  pout?: {
    work?: string[];
    idle?: string[];
  };
  workPoke?: Record<string, string[]>;
  system?: Record<string, string[]>;
  drag?: { grabbed?: { idle?: string[]; work?: string[]; sleeping?: string[] }; dropped?: string[]; droppedSleeping?: string[] };
  sleep?: { doze?: string[]; wake?: { nap?: string[]; doze?: string[] }; startledWork?: string[] };
  idleByTime?: Partial<Record<IdleTimeSlot, string[]>>;
  toy?: {
    feather?: string[];
    yarn?: string[];
    selectFeather?: string[];
    selectYarn?: string[];
    putAway?: string[];
    busy?: string[];
  };
}

export interface CustomQuotesFile {
  states?: Record<string, string[]>;
  ambient?: string[];
  languages?: Partial<Record<SupportedLang, Partial<QuoteBook>>>;
}

export interface CompanionSnapshot {
  activeSkinId: string;
  availableSkins: SkinSummary[];
  antigravityRunning: boolean;
  visibilityOverride: VisibilityOverride;
  characterVisible: boolean;
  backgroundTasksActive: boolean;
  activeWorkCategory: string | null;
  isAgentWorking: boolean;
  pose: string;
  pendingPose: string | null;
  pendingFramePaths: string[];
  poseLayout: PoseLayout;
  action: ActionDef | undefined;
  poseLabel: string;
  framePath: string | null;
  framePaths: string[];
  frameIndex: number;
  frameCount: number;
  bubble: BubbleState | PoseBubbleState | null;
  context: ContextInfo | null;
  quota: QuotaInfo;
  toy: ToyState;
  modelName: string;
  tool: string | null;
  config: TuiConfig;
  showHelp: boolean;
  t: (key: string, values?: Record<string, string | number>) => string;
}

export interface CompanionEngineOptions {
  skin?: string;
  alwaysShow?: boolean;
  presenceDetector?: (now: number, hook: HookSessionState | null, telemetry: TelemetryPayload | null) => boolean;
  backgroundTaskMonitor?: (hint: HookHintConversation | null, antigravityRunning: boolean, now: number) => boolean;
  transitionMode?: TransitionMode;
  paths?: Partial<CompanionPaths>;
  renderer?: RendererKind | string;
  scale?: ScaleMode | string;
  language?: string;
  playerName?: string;
  minPoseDwellMs?: number;
  workToIdleHoldMs?: number;
  poseBubbleRefreshMs?: number;
  enableQuotaPolling?: boolean;
  fetchQuota?: () => Promise<PluginQuotaData>;
  quotaPollIntervalMs?: number;
  onQuotaUpdate?: () => void;
  random?: () => number;
  claimGreeting?: (day: string, scene: string) => boolean;
  /** `always` keeps the TUI behaviour; `docked-only` schedules ambient `edge_peek` only while docked at the right edge. */
  edgePeekMode?: 'always' | 'docked-only';
  initialEdgeDocked?: boolean;
}

export interface RunTuiOptions extends CompanionEngineOptions {
  mouse?: boolean;
}

export interface HandleActionResult {
  visibilityOverride?: VisibilityOverride;
  characterVisible?: boolean;
  rendererChanged?: boolean;
  renderer?: RendererKind;
  scale?: ScaleMode;
  petted?: boolean;
  poked?: boolean;
  fed?: boolean;
  pinned?: string;
  auto?: boolean;
  language?: SupportedLang;
  showBubble?: boolean;
  quotaSelection?: string | null;
  quotaRefreshed?: boolean;
  toy?: ToyKind | null;
  toyAction?: string;
  toyBusy?: boolean;
  showHelp?: boolean;
  skin?: string;
}

export interface CompanionEngine {
  tick(now?: number): CompanionSnapshot;
  handleAction(name: TuiActionName, now?: number): HandleActionResult;
  beginGrab(now?: number): { grabbing: boolean };
  endGrab(now?: number): { dropped: boolean };
  refreshGrabBubble(now?: number): boolean;
  showNotice(text: string, style?: BubbleStyle, now?: number, durationMs?: number): void;
  setPlayerName(rawName: string, now?: number): { playerName: string };
  setLanguage(lang: SupportedLang, now?: number): { language: SupportedLang };
  setSkin(selection: string, now?: number): { skin: string };
  setQuotaSelection(poolId: string | null, now?: number): { quotaSelection: string | null };
  cycleQuotaPool(delta?: 1 | -1, now?: number): { quotaSelection: string | null };
  setToy(kind: ToyKind | null, now?: number): { toy: ToyKind | null };
  setAlwaysShow(enabled: boolean, now?: number): { alwaysShow: boolean; characterVisible: boolean };
  setEdgeDocked(docked: boolean, now?: number): { edgeDocked: boolean };
  popBubble(now?: number): { popped: boolean };
  getFirstFramePaths(): string[];
  selectPose(poseId: string | null, options?: PoseSelectionOptions, now?: number): PoseSelectionResult;
  dispose?: () => void;
  flushPersist?: () => void;
  readonly actions: ActionDef[];
  readonly config: TuiConfig;
  readonly paths: CompanionPaths;
}

export interface PokeReaction {
  id: string;
  reason?: 'work' | 'idle';
  text?: string;
  token?: string;
  until?: number;
}

export interface PetPokesController {
  resolve(work: string, now: number): PokeReaction | undefined;
  reset(): void;
  react(state: string, now: number, language?: string, availableActionIds?: Set<string>): PokeReaction | null;
  finish(token: string): boolean;
}

export interface ClipPlaybackState {
  key: string;
  state: string;
  token: number;
  deadline: number;
  complete?: (now?: number) => void;
}

export interface HookOneShotResult {
  state: string;
  token?: string;
}

export interface EventBubbleInput {
  state: string;
  eventId?: string;
  turnId?: string | null;
  bubbleEvents?: HookBubbleEvent[];
  quotaAlert?: string | null;
  quotaLow?: boolean;
  activityAt?: number;
  idleEligible?: boolean;
  routine?: Routine;
  quotaTier?: QuotaTier;
  quotaLabel?: string | null;
  availableActionIds?: Set<string>;
  autoMode?: boolean;
  work?: string | null;
  recovering?: boolean;
}

export interface EventBubblePick {
  id: string;
  prefix?: string;
  text?: string;
  ambient?: boolean;
}

export interface FallbackContextRaw {
  available?: boolean;
  conversationId?: string | null;
  usedTokens?: number;
  limit?: number;
  percent?: number;
  usedLabel?: string;
  limitLabel?: string;
  cacheHitPercent?: number | null;
  modelLabel?: string | null;
}

export interface PluginPoseSchedulerModule {
  workPoseMs?: number;
  leasedWork(hook: HookSessionState | null, now?: number): string | null;
  isWorkRecovering?: (hook: HookSessionState | null, now?: number) => boolean;
}

export interface PluginRuntimePathsModule {
  claimRoutineGreeting(surface: string, day: string, scene: string, path?: string): boolean;
  readHookState(
    path?: string,
    activePath?: string,
    now?: number,
    requestedId?: string
  ): HookSessionState | null;
}

export interface PluginIdleModule {
  oneShotMs: number;
  clipTimeoutMs?: number;
  quietPeriod?: (random: () => number) => number;
  createClipPlayback(): {
    readonly active: ClipPlaybackState | undefined;
    finish(token?: number, now?: number): boolean;
    cancel(now?: number): boolean;
    expire(now: number): void;
    resolve(
      candidate: { key: string; state: string } | null | undefined,
      now: number,
      opts?: { interrupt?: boolean; ready?: boolean }
    ): ClipPlaybackState | undefined;
  };
  createSleepEdges(): (state: string, context: { routine: Routine; hasActiveWork: boolean; availableActionIds: Set<string>; eligible: boolean }) => string | null;
  createHookOneShots(): {
    resolve(hook: HookSessionState | null, now: number): HookOneShotResult | null;
    finish(token: string): boolean;
  };
  createIdleCycle(
    actions: ActionDef[],
    random?: () => number
  ): ((now: number, activityAt: number, ambientChatter: boolean, lowQuota: boolean, context?: { routine?: Routine; quotaTier?: QuotaTier }) => string) & {
    clipKey?: (id: string) => number | undefined;
    finish?: (id: string, now: number, key?: number) => void;
  };
}

export interface ToyPlayController {
  readonly kind: ToyKind | null;
  readonly burst: number;
  readonly playbackToken: string | undefined;
  select(value: ToyKind | null): void;
  approach(state: string, now: number, manual?: boolean, language?: string): { action: string; text: string } | null;
  finish(token: string | undefined, now: number): boolean;
  resolve(state: string, now: number): string | null;
}

export interface PluginInteractionsModule {
  bubbleDurationMs?: number;
  toyCooldownMs: number;
  toyKinds: ToyKind[];
  createDailyGreeting(claim?: (day: string, scene: string) => boolean): (input: EventBubbleInput) => EventBubblePick | null;
  createEventBubbles(
    random?: () => number,
    greet?: ReturnType<PluginInteractionsModule['createDailyGreeting']>
  ): (
    input: EventBubbleInput,
    now: number,
    quiet?: boolean,
    opts?: { enabled?: boolean; ready?: boolean }
  ) => EventBubblePick | null;
  createPetPokes(random?: () => number): PetPokesController;
  isPetting(id: string): boolean;
  createSleepTaps(): { reset(): void; tap(now: number): boolean };
  createToyPlay(random?: () => number): ToyPlayController;
  isWorking(state: string): boolean;
}

export interface PluginQuoteThrottleModule {
  bubbleDurationMs?: number;
  minDisplayMs?: number;
}

export interface PluginQuotesModule {
  createQuotePicker(
    book: QuoteBook,
    random?: () => number
  ): (id: string, allowAmbient?: boolean) => string | undefined;
  mergeQuotes(
    actionIds: string[],
    builtIn: Partial<QuoteBook> | null | undefined,
    custom?: Partial<QuoteBook> | null
  ): QuoteBook;
  mergeLocalizedQuotes(
    actionIds: string[],
    builtIn: Partial<QuoteBook>,
    localized: { zh: Partial<QuoteBook>; ja: Partial<QuoteBook>; 'zh-TW': Partial<QuoteBook> },
    custom?: CustomQuotesFile | null
  ): { en: QuoteBook; zh: QuoteBook; ja: QuoteBook; 'zh-TW': QuoteBook };
}

export interface ContextSelection {
  id: string | null | undefined;
  appDataDir: string | null;
  brain?: string;
}

export interface PluginContextModule {
  createContextSource(options?: {
    activeConversationFile?: string;
    clock?: () => number;
    pollMs?: number;
  }): {
    select(conversationId: string | undefined, hook: HookSessionState | null, appDataDir?: string): ContextSelection;
    read(selection: ContextSelection, activity?: string | number | null): FallbackContextRaw | null;
  };
}

export interface PluginI18nModule {
  t(language: string, key: string, values?: Record<string, string | number>): string;
  actionLabel(language: string, action?: ActionDef | null): string;
  quotaName(language: string, name: string): string;
}

export interface PluginQuotaFormatModule {
  formatCountdown(resetTime: string, now?: number, language?: string): string | null;
}

export interface PluginQuotaModule {
  quotaRefreshIntervalMs: number;
  quotaSnapshotMaxAgeMs: number;
  quotaEntries: Array<{ id: string; key: string; bucket: string; name: string; period: string }>;
  isQuotaSelection(id: unknown): boolean;
  freshQuota(quota: PluginQuotaData | null | undefined, quotaUpdatedAt: number | null | undefined, now?: number): PluginQuotaData;
  quotaPool(quota: PluginQuotaData | null | undefined, id: string): { name: string; fraction: number; resetTime: string | null } | undefined;
  quotaSignals(previous: PluginQuotaData | null | undefined, current: PluginQuotaData | null | undefined): { low: boolean; reset: boolean };
}

export interface PluginQuotaClientModule {
  fetchAgyQuota(opts?: { executable?: string; timeoutMs?: number }): Promise<PluginQuotaData>;
}
