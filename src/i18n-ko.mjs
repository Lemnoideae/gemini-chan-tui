import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { getPaths } from './paths.mjs';
import { formatPlayerDialogue } from './player-name.mjs';

const sidecarUrl = (/** @type {string} */ rel) =>
  pathToFileURL(join(getPaths().pluginDir, 'sidecars', 'gemini_chan', rel)).href;

const [
  { t: pluginT, actionLabel: pluginActionLabel, quotaName: pluginQuotaName },
  { formatCountdown: pluginFormatCountdown }
] = await Promise.all([
  /** @type {Promise<import('./types.d.ts').PluginI18nModule>} */ (import(sidecarUrl('i18n.mjs'))),
  /** @type {Promise<import('./types.d.ts').PluginQuotaFormatModule>} */ (import(sidecarUrl('quota-format.mjs')))
]);

/** @type {readonly import('./types.d.ts').SupportedLang[]} */
export const SUPPORTED_LANGS = ['ko', 'en', 'ja', 'zh', 'zh-TW'];
/** @type {import('./types.d.ts').SupportedLang} */
export const DEFAULT_LANG = 'ko';

/** @param {import('./types.d.ts').SupportedLang} lang @param {import('./types.d.ts').SkinSummary} skin */
export function skinLabel(lang, skin) {
  if (skin.id === 'auto') return t(lang, 'overlay.skinAuto');
  if (skin.id === 'default') return t(lang, 'overlay.skinDefault');
  if (skin.id === 'pajamas' && lang === 'ko') return '별빛 파자마';
  return skin.names?.[lang] || skin.name;
}

/**
 * Normalize a locale tag into a supported TUI language code.
 * @param {string | undefined | null} lang
 * @returns {import('./types.d.ts').SupportedLang}
 */
export function normalizeLanguage(lang) {
  const tag = String(lang || '').trim().toLowerCase().replaceAll('_', '-');
  if (/^zh-(?:tw|hk|mo|hant)(?:-|$)/.test(tag)) return 'zh-TW';
  const normalized = tag.split('-')[0];
  return SUPPORTED_LANGS.includes(/** @type {import('./types.d.ts').SupportedLang} */ (normalized))
    ? /** @type {import('./types.d.ts').SupportedLang} */ (normalized)
    : DEFAULT_LANG;
}

/** @type {Record<string, string>} */
export const KO_ACTION_COPY = {
  idle: '대기 중',
  thinking: '고민 중',
  coding: '코딩 중',
  reading: '자료 읽는 중',
  running: '실행 중',
  done: '작업 완료!',
  error: '에러 깜짝!',
  low_quota: '할당량 간당간당',
  petting: '쓰담쓰담 ♡',
  reset_hype: '할당량 풀충전! ✧',
  searching: '단서 찾는 중',
  sweat: '열심히 다듬는 중',
  sleeping: '낮잠 자는 중',
  coffee: '커피 타임',
  proud: '으쓱으쓱',
  music: '리듬 타는 중',
  waiting: '기다리는 중',
  magic: '별빛 마법 ✦',
  spin: '빙그르르 한 바퀴',
  wave: '손 흔들며 인사 ✿',
  wrench: '렌치 수리 중',
  notes: '메모 중',
  brainstorm: '반짝 아이디어',
  dangling: '대롱대롱',
  eat_tokens: '토큰 냠냠',
  edge_peek: '빼꼼 인사',
  holo_desk: '홀로그램 책상',
  holo_panels: '공중 패널 정리',
  pout_turn: '삐짐 모드',
  morning_stretch: '아침 기지개 ☀',
  noon_wrist_stretch: '손목 스트레칭',
  evening_lamp: '달빛 무드등 ☽',
  bedtime_blanket: '별빛 이불 ☾',
  planet_flick: '행성 톡톡 🪐',
  head_tilt_wait: '갸웃 대기',
  pet_nuzzle: '볼 비비기 ♡',
  quota_half: '별병 절반 ✧'
};

/** @type {Record<string, string>} */
export const KO_WORK_POKE = {
  thinking: '쉿, 지금 생각 중이라냥!',
  coding: '지금 코딩 중이야, 찌르지 마~',
  reading: '여기 집중해서 읽고 있다냥…',
  running: '실행 중이야! 잠깐만 기다려~',
  searching: '탐정 모드 방해 금지다냥!',
  sweat: '열심히 다듬는 중! 잠깐만 기다려~',
  wrench: '나사 반 바퀴만 더 조이면 돼!',
  notes: '적고 있는 거 잊어버리잖아~',
  holo_desk: '홀로그램 만지면 어긋난다냥!',
  holo_panels: '화면 흔들지 마~ 집중 중이야!',
  default: '지금 바쁘다냥! 끝나고 놀아줄게~'
};

/** @type {Record<string, string>} */
const KO_UI_COPY = {
  'Default model': '기본 모델',
  'Auto · Follow Agent': '자동 · 에이전트 연동',
  'Resets in {time}': '{time} 후 초기화',
  'Reset due': '초기화 대기 중',
  'Quota {model}': '할당량 {model}'
};

/** @type {Record<string, Record<import('./types.d.ts').SupportedLang, string>>} */
const TUI_UI_COPY = {
  'tui.bubblesMuted': {
    ko: '  (말풍선 꺼짐 — b 키로 켜기)',
    en: '  (bubbles muted — press b to enable)',
    ja: '  (吹き出しオフ — b でオン)',
    zh: '  (气泡已关闭 — 按 b 开启)', 'zh-TW': '  (氣泡已關閉 — 按 b 開啟)'
  },
  'tui.ctxWaiting': {
    ko: 'CTX   agy 턴 대기 중...',
    en: 'CTX   waiting for agy turn...',
    ja: 'CTX   agy ターン待機中...',
    zh: 'CTX   等待 agy 回合...', 'zh-TW': 'CTX   等待 agy 回合...'
  },
  'tui.quotaWaiting': {
    ko: 'Quota agy / statusLine 대기 중...',
    en: 'Quota waiting for agy / statusLine...',
    ja: 'Quota agy / statusLine 待機中...',
    zh: 'Quota 等待 agy / statusLine...', 'zh-TW': 'Quota 等待 agy / statusLine...'
  },
  'tui.quota.stale': {
    ko: '이전 값',
    en: 'stale',
    ja: '前回値',
    zh: '旧数据', 'zh-TW': '舊數據'
  },
  'tui.toy.selectFeather': {
    ko: '깃털 낚시대 준비 완료! e 키로 흔들어 줘',
    en: 'Feather Wand ready! Press e to play',
    ja: '猫じゃらし準備OK！eキーで遊ぼう',
    zh: '羽毛逗猫棒准备好啦！按 e 一起玩', 'zh-TW': '羽毛逗貓棒準備好啦！按 e 一起玩'
  },
  'tui.toy.selectYarn': {
    ko: '털실 공 꺼냈다! e 키로 굴려 줘',
    en: 'Yarn Ball out! Press e to roll',
    ja: '毛糸玉を出したよ！eキーで転がそう',
    zh: '毛线球拿出来啦！按 e 滚动它', 'zh-TW': '毛線球拿出來啦！按 e 滾動它'
  },
  'tui.toy.putAway': {
    ko: '장난감 정리 끝! 다시 작업 대기 중',
    en: 'Toy put away! Back on standby',
    ja: 'おもちゃを片付けたよ！待機に戻るね',
    zh: '玩具收好啦！回到待机状态', 'zh-TW': '玩具收好啦！回到待機狀態'
  },
  'tui.toy.busy': {
    ko: '지금은 작업 중이라 끝나고 놀자!',
    en: 'Busy right now — let’s play after this!',
    ja: '今は作業中だから終わってから遊ぼうね！',
    zh: '现在正忙着干活，等会儿再陪我玩呀！', 'zh-TW': '現在正忙著工作，等一下再陪我玩呀！'
  },
  'tui.quotaLabel': {
    ko: 'Quota',
    en: 'Quota',
    ja: 'Quota',
    zh: 'Quota', 'zh-TW': 'Quota'
  },
  'tui.tooSmall': {
    ko: '패인이 너무 작아요',
    en: 'Pane too small',
    ja: 'ペインが小さすぎます',
    zh: '窗格太小', 'zh-TW': '窗格太小'
  },
  'overlay.bubble': {ko:'말풍선', en:'Bubble', ja:'吹き出し', zh:'气泡', 'zh-TW': '氣泡'},
  'overlay.ctx': {ko:'컨텍스트', en:'Context', ja:'コンテキスト', zh:'上下文', 'zh-TW': '上下文'},
  'overlay.quota': {ko:'할당량', en:'Quota', ja:'クォータ', zh:'配额', 'zh-TW': '配額'},
  'overlay.layer': {ko:'레이어', en:'Layer', ja:'レイヤー', zh:'图层', 'zh-TW': '圖層'},
  'overlay.top': {ko:'일반 상단', en:'Top', ja:'上部', zh:'顶部', 'zh-TW': '頂部'},
  'overlay.overlay': {ko:'오버레이', en:'Overlay', ja:'オーバーレイ', zh:'覆盖层', 'zh-TW': '覆蓋層'},
  'overlay.size': {ko:'크기', en:'Size', ja:'サイズ', zh:'大小', 'zh-TW': '大小'},
  'overlay.pet': {ko:'쓰다듬기', en:'Pet', ja:'なでる', zh:'抚摸', 'zh-TW': '撫摸'},
  'overlay.poke': {ko:'찌르기', en:'Poke', ja:'つつく', zh:'戳一戳', 'zh-TW': '戳一戳'},
  'overlay.feed': {ko:'간식', en:'Feed', ja:'おやつ', zh:'喂食', 'zh-TW': '餵食'},
  'overlay.auto': {ko:'자동', en:'Auto', ja:'自動', zh:'自动', 'zh-TW': '自動'},
  'overlay.next': {ko:'다음 포즈', en:'Next pose', ja:'次のポーズ', zh:'下个姿势', 'zh-TW': '下個姿勢'},
  'overlay.hide': {ko:'숨기기', en:'Hide', ja:'隠す', zh:'隐藏', 'zh-TW': '隱藏'},
  'overlay.quit': {ko:'종료', en:'Quit', ja:'終了', zh:'退出', 'zh-TW': '退出'},
  'overlay.show': {ko:'표시', en:'Show', ja:'表示', zh:'显示', 'zh-TW': '顯示'},
  'overlay.alwaysShow': {ko:'항상 표시', en:'Always show', ja:'常に表示', zh:'始终显示', 'zh-TW': '始終顯示'},
  'overlay.widgets': {ko:'위젯', en:'Widgets', ja:'ウィジェット', zh:'小组件', 'zh-TW': '小組件'},
  'overlay.character': {ko:'캐릭터', en:'Character', ja:'キャラクター', zh:'角色', 'zh-TW': '角色'},
  'overlay.actions': {ko:'동작', en:'Actions', ja:'アクション', zh:'动作', 'zh-TW': '動作'},
  'overlay.poses': {ko:'포즈', en:'Poses', ja:'ポーズ', zh:'姿势', 'zh-TW': '姿勢'},
  'overlay.poseGroup.work': {ko:'작업', en:'Work', ja:'作業', zh:'工作', 'zh-TW': '工作'},
  'overlay.poseGroup.reaction': {ko:'반응', en:'Reactions', ja:'リアクション', zh:'反应', 'zh-TW': '反應'},
  'overlay.poseGroup.vibe': {ko:'일상', en:'Idle', ja:'日常', zh:'日常', 'zh-TW': '日常'},
  'overlay.toy': {ko:'장난감', en:'Toy', ja:'おもちゃ', zh:'玩具', 'zh-TW': '玩具'},
  'overlay.toyFeather': {ko:'깃털', en:'Feather', ja:'羽根', zh:'羽毛', 'zh-TW': '羽毛'},
  'overlay.toyYarn': {ko:'실뭉치', en:'Yarn', ja:'毛糸玉', zh:'毛线球', 'zh-TW': '毛線球'},
  'overlay.toyNone': {ko:'장난감 정리', en:'Put toy away', ja:'おもちゃを片付ける', zh:'收起玩具', 'zh-TW': '收起玩具'},
  'overlay.quotaPool': {ko:'할당량 풀', en:'Quota pool', ja:'クォータプール', zh:'配额池', 'zh-TW': '配額池'},
  'overlay.refreshQuota': {ko:'할당량 새로고침', en:'Refresh quota', ja:'クォータを更新', zh:'刷新配额', 'zh-TW': '刷新配額'},
  'overlay.ctxReadout': {ko:'컨텍스트 표시', en:'Context display', ja:'コンテキスト表示', zh:'上下文显示', 'zh-TW': '上下文顯示'},
  'overlay.percent': {ko:'백분율', en:'Percent', ja:'パーセント', zh:'百分比', 'zh-TW': '百分比'},
  'overlay.tokens': {ko:'토큰', en:'Tokens', ja:'トークン', zh:'令牌', 'zh-TW': '令牌'},
  'overlay.shadow': {ko:'그림자', en:'Shadow', ja:'影', zh:'阴影', 'zh-TW': '陰影'},
  'overlay.shadow.off': {ko:'끄기', en:'Off', ja:'オフ', zh:'关闭', 'zh-TW': '關閉'},
  'overlay.shadow.soft': {ko:'약하게', en:'Soft', ja:'弱め', zh:'柔和', 'zh-TW': '柔和'},
  'overlay.shadow.medium': {ko:'보통', en:'Medium', ja:'標準', zh:'适中', 'zh-TW': '適中'},
  'overlay.shadow.strong': {ko:'강하게', en:'Strong', ja:'強め', zh:'较强', 'zh-TW': '較強'},
  'overlay.anchor': {ko:'기준 모서리', en:'Anchor', ja:'基準位置', zh:'锚点', 'zh-TW': '錨點'},
  'overlay.anchor.bottom-right': {ko:'오른쪽 아래', en:'Bottom right', ja:'右下', zh:'右下', 'zh-TW': '右下'},
  'overlay.anchor.bottom-left': {ko:'왼쪽 아래', en:'Bottom left', ja:'左下', zh:'左下', 'zh-TW': '左下'},
  'overlay.anchor.top-right': {ko:'오른쪽 위', en:'Top right', ja:'右上', zh:'右上', 'zh-TW': '右上'},
  'overlay.anchor.top-left': {ko:'왼쪽 위', en:'Top left', ja:'左上', zh:'左上', 'zh-TW': '左上'},
  'overlay.resetPositions': {ko:'위치 초기화', en:'Reset positions', ja:'位置をリセット', zh:'重置位置', 'zh-TW': '重置位置'},
  'overlay.language': {ko:'언어', en:'Language', ja:'言語', zh:'语言', 'zh-TW': '語言'},
  'overlay.skin': {ko:'의상', en:'Outfit', ja:'衣装', zh:'服装', 'zh-TW': '服裝'},
  'overlay.skinAuto': {ko:'자동', en:'Auto', ja:'自動', zh:'自动', 'zh-TW': '自動'},
  'overlay.ringDisplay.always': {ko:'항상 표시', en:'Always', ja:'常に表示', zh:'始终显示', 'zh-TW':'一律顯示'},
  'overlay.ringDisplay.click': {ko:'클릭 시 표시', en:'Show on click', ja:'クリックで表示', zh:'点击显示', 'zh-TW':'點擊顯示'},
  'overlay.ringDisplay.hidden': {ko:'숨김', en:'Hidden', ja:'非表示', zh:'隐藏', 'zh-TW':'隱藏'},
  'overlay.skinDefault': {ko:'기본', en:'Default', ja:'標準', zh:'默认', 'zh-TW': '默認'},
  'tui.help.skin': {ko:'o / O      의상 순환', en:'o / O      Cycle outfit', ja:'o / O      衣装切替', zh:'o / O      切换服装', 'zh-TW': 'o / O      切換服裝'},
  'overlay.ctxCardTitle': {ko:'컨텍스트 상세', en:'Context details', ja:'コンテキスト詳細', zh:'上下文详情', 'zh-TW': '上下文詳情'},
  'overlay.quotaCardTitle': {ko:'할당량 상세', en:'Quota details', ja:'クォータ詳細', zh:'配额详情', 'zh-TW': '配額詳情'},
  'overlay.cacheHit': {ko:'캐시 적중률', en:'Cache hit', ja:'キャッシュヒット率', zh:'缓存命中率', 'zh-TW': '緩存命中率'},
  'overlay.noData': {ko:'데이터 없음', en:'No data', ja:'データなし', zh:'暂无数据', 'zh-TW': '暫無數據'},
  'tui.standby.title': { ko: 'Antigravity 대기 중', en: 'Waiting for Antigravity', ja: 'Antigravity 待機中', zh: '等待 Antigravity', 'zh-TW': '等待 Antigravity' },
  'tui.standby.hidden': { ko: '캐릭터 숨김 상태 (h로 표시)', en: 'Character hidden (h to show)', ja: 'キャラクター非表示 (h で表示)', zh: '角色已隐藏 (按 h 显示)', 'zh-TW': '角色已隱藏 (按 h 顯示)' },
  'tui.standby.hint': { ko: 'h 표시 토글 · ? 도움말 · q 종료', en: 'h show/hide · ? help · q quit', ja: 'h 表示切替 · ? ヘルプ · q 終了', zh: 'h 显示切换 · ? 帮助 · q 退出', 'zh-TW': 'h 顯示切換 · ? 幫助 · q 退出' },
  'tui.help.visibility': { ko: 'h          캐릭터 표시 전환', en: 'h          Toggle character visibility', ja: 'h          キャラクター表示切替', zh: 'h          切换角色显示', 'zh-TW': 'h          切換角色顯示' },
  'tui.hint.wide': {
    ko: '?:도움말', en: '?:help', ja: '?:ヘルプ', zh: '?:帮助', 'zh-TW': '?:幫助'
  },
  'tui.hint.narrow': {
    ko: '?:도움말', en: '?:help', ja: '?:ヘルプ', zh: '?:帮助', 'zh-TW': '?:幫助'
  },
  'tui.help.title': {
    ko: 'Gemini-chan TUI 단축키',
    en: 'Gemini-chan TUI Controls',
    ja: 'Gemini-chan TUI 操作キー',
    zh: 'Gemini-chan TUI 快捷键', 'zh-TW': 'Gemini-chan TUI 快捷鍵'
  },
  'tui.help.renderer': {
    ko: 'Alt+A      Kitty / Halfblock 전환',
    en: 'Alt+A      Switch Kitty / Halfblock',
    ja: 'Alt+A      Kitty / Halfblock 切替',
    zh: 'Alt+A      切换 Kitty / Halfblock', 'zh-TW': 'Alt+A      切換 Kitty / Halfblock'
  },
  'tui.help.scale': {
    ko: 's/0-6  배율 (정수 배율 크롭)',
    en: 's/0-6  Scale (integer scales crop)',
    ja: 's/0-6  拡大率 (整数倍率は切抜き)',
    zh: 's/0-6  缩放 (整数缩放裁剪)', 'zh-TW': 's/0-6  縮放 (整數縮放裁剪)'
  },
  'tui.help.pet': {
    ko: 'p / Space  쓰다듬기 (머리 쓰담)',
    en: 'p / Space  Pet (head pat)',
    ja: 'p / Space  なでる (頭なで)',
    zh: 'p / Space  抚摸 (摸头)', 'zh-TW': 'p / Space  撫摸 (摸頭)'
  },
  'tui.help.poke': {
    ko: 't          작업 중 콕 찌르기',
    en: 't          Poke while working',
    ja: 't          作業中につつく',
    zh: 't          工作中戳一戳', 'zh-TW': 't          工作中戳一戳'
  },
  'tui.help.feed': {
    ko: 'f          토큰 간식 주기',
    en: 'f          Feed token snacks',
    ja: 'f          トークンおやつ',
    zh: 'f          喂 Token 零食', 'zh-TW': 'f          餵 Token 零食'
  },
  'tui.help.pin': {
    ko: 'm / ] / [  동작 선택 피커 / 다음·이전 고정',
    en: 'm / ] / [  Pose picker / Cycle pinned pose',
    ja: 'm / ] / [  ポーズ選択 / 前後のポーズ固定',
    zh: 'm / ] / [  动作选择器 / 切换固定动作', 'zh-TW': 'm / ] / [  動作選擇器 / 切換固定動作'
  },
  'tui.help.auto': {
    ko: 'a          자동 모드 복귀',
    en: 'a          Auto mode (follow agent)',
    ja: 'a          自動モードに戻る',
    zh: 'a          恢复自动跟随', 'zh-TW': 'a          恢復自動跟隨'
  },
  'tui.help.lang': {
    ko: 'l          언어 순환 (KO/EN/JA/ZH)',
    en: 'l          Language (KO/EN/JA/ZH)',
    ja: 'l          言語切替 (KO/EN/JA/ZH)',
    zh: 'l          切换语言 (KO/EN/JA/ZH)', 'zh-TW': 'l          切換語言 (KO/EN/JA/ZH)'
  },
  'tui.help.name': {
    ko: 'n          플레이어 이름 설정',
    en: 'n          Set player name',
    ja: 'n          プレイヤー名を設定',
    zh: 'n          设置玩家昵称', 'zh-TW': 'n          設置玩家暱稱'
  },
  'tui.help.bubbles': {
    ko: 'b          말풍선 켜기 / 끄기',
    en: 'b          Toggle speech bubbles',
    ja: 'b          吹き出しオン/オフ',
    zh: 'b          开关气泡', 'zh-TW': 'b          開關氣泡'
  },
  'tui.help.quota': {
    ko: 'u / g      할당량 풀 전환 / 새로고침',
    en: 'u / g      Cycle quota pool / Refresh',
    ja: 'u / g      クォータ切替 / 再取得',
    zh: 'u / g      切换配额池 / 刷新', 'zh-TW': 'u / g      切換配額池 / 刷新'
  },
  'tui.help.toy': {
    ko: 'w / e      장난감 전환 / 놀아주기',
    en: 'w / e      Cycle toy / Play with toy',
    ja: 'w / e      おもちゃ切替 / 遊ぶ',
    zh: 'w / e      切换玩具 / 逗猫玩', 'zh-TW': 'w / e      切換玩具 / 逗貓玩'
  },
  'tui.drag.grabbedIdle': { ko: '앗, 갑자기 들면 놀라잖아! 😳', en: 'Whoa, my paws are off the ground!', ja: 'わっ、急に持ち上げないで！', zh: '哇，突然把我举起来了！', 'zh-TW': '哇，突然把我舉起來了！' },
  'tui.drag.grabbedWork': { ko: '앗, 코드 보다가 들렸어! 💦', en: 'Whoa, I was working on that!', ja: 'わっ、作業中だよ！', zh: '哇，我还在工作呢！', 'zh-TW': '哇，我還在工作呢！' },
  'tui.drag.dropped': { ko: '툭 내려놓고 끝이야? 흥! 😤', en: 'Just dropping me off? Hmph!', ja: '降ろして終わり？ もう！', zh: '放下就完事了？哼！', 'zh-TW': '放下就完事了？哼！' },
  'tui.copy.done': { ko: '복사됨 ({n}자)', en: 'Copied ({n} chars)', ja: 'コピーしました ({n}文字)', zh: '已复制 ({n}字)', 'zh-TW': '已複製 ({n}字)' },
  'tui.help.mouse': {
    ko: 'x       마우스 (잡기/복사, Shift=선택)',
    en: 'x       Mouse (grab/copy, Shift=select)',
    ja: 'x       マウス (掴み/コピー, Shift=選択)',
    zh: 'x       鼠标 (拎起/复制, Shift=选择)', 'zh-TW': 'x       鼠標 (拎起/複製, Shift=選擇)'
  },
  'tui.mouse.enabled': {
    ko: '마우스 켜짐', en: 'Mouse enabled', ja: 'マウスをオンにしました', zh: '鼠标已开启', 'zh-TW': '鼠標已開啓'
  },
  'tui.mouse.disabled': {
    ko: '마우스 꺼짐 (일반 드래그 가능)', en: 'Mouse disabled (drag to select)', ja: 'マウスをオフにしました (ドラッグ選択可)', zh: '鼠标已关闭 (可拖动选择)', 'zh-TW': '鼠標已關閉 (可拖動選擇)'
  },
  'tui.help.help': {
    ko: '?          이 도움말 닫기',
    en: '?          Close this help',
    ja: '?          このヘルプを閉じる',
    zh: '?          关闭此帮助', 'zh-TW': '?          關閉此幫助'
  },
  'tui.help.quit': {
    ko: 'q / Ctrl+C 종료',
    en: 'q / Ctrl+C Quit',
    ja: 'q / Ctrl+C 終了',
    zh: 'q / Ctrl+C 退出', 'zh-TW': 'q / Ctrl+C 退出'
  },
  'tui.picker.title': { ko: '동작 선택', en: 'Select Pose', ja: 'ポーズ選択', zh: '选择动作', 'zh-TW': '選擇動作' },
  'tui.picker.autoItem': { ko: '자동 모드 복귀', en: 'Auto Mode (Follow Agent)', ja: '自動モードに戻る', zh: '恢复自动模式', 'zh-TW': '恢復自動模式' },
  'tui.picker.searchPlaceholder': { ko: 'i/a 로 검색...', en: 'i/a to search...', ja: 'i/a で検索...', zh: '按 i/a 搜索...', 'zh-TW': '按 i/a 搜索...' },
  'tui.picker.empty': { ko: '일치하는 동작이 없습니다', en: 'No matching poses', ja: '一致するポーズがありません', zh: '没有匹配的动作', 'zh-TW': '沒有匹配的動作' },
  'tui.picker.once': { ko: '1회', en: 'once', ja: '1回', zh: '单次', 'zh-TW': '單次' },
  'tui.picker.loop': { ko: '루프', en: 'loop', ja: 'ループ', zh: '循环', 'zh-TW': '循環' },
  'tui.picker.hintNormal.wide': {
    ko: 'hjkl/↑↓:이동  i/a:검색  ←→/Tab:1회·루프  Enter:확정  Esc:닫기',
    en: 'hjkl/↑↓:Move  i/a:Search  ←→/Tab:Once/Loop  Enter:Select  Esc:Close',
    ja: 'hjkl/↑↓:移動  i/a:検索  ←→/Tab:1回/循環  Enter:決定  Esc:閉じる',
    zh: 'hjkl/↑↓:移动  i/a:搜索  ←→/Tab:单次/循环  Enter:确定  Esc:关闭', 'zh-TW': 'hjkl/↑↓:移動  i/a:搜索  ←→/Tab:單次/循環  Enter:確定  Esc:關閉'
  },
  'tui.picker.hintNormal.narrow': {
    ko: 'hjkl:이동 i:검색 Enter:선택 Esc:닫기', en: 'hjkl:move i:search Enter:ok Esc:close',
    ja: 'hjkl:移動 i:検索 Enter:決定 Esc:閉', zh: 'hjkl:移动 i:搜索 Enter:选 Esc:关', 'zh-TW': 'hjkl:移動 i:搜索 Enter:選 Esc:關'
  },
  'tui.picker.hintInsert.wide': {
    ko: '입력:필터  ↑↓:이동  Tab:1회·루프  Enter:확정  Esc:일반모드',
    en: 'Type:Filter  ↑↓:Move  Tab:Once/Loop  Enter:Select  Esc:Normal',
    ja: '入力:絞込  ↑↓:移動  Tab:1回/循環  Enter:決定  Esc:通常',
    zh: '输入:筛选  ↑↓:移动  Tab:单次/循环  Enter:确定  Esc:普通', 'zh-TW': '輸入:篩選  ↑↓:移動  Tab:單次/循環  Enter:確定  Esc:普通'
  },
  'tui.picker.hintInsert.narrow': {
    ko: '입력:필터 ↑↓:이동 Enter:선택 Esc:일반', en: 'Type:filter ↑↓:move Enter:ok Esc:normal',
    ja: '入力:絞込 ↑↓:移動 Enter:決定 Esc:通常', zh: '输入:筛选 ↑↓:移动 Enter:选 Esc:普通', 'zh-TW': '輸入:篩選 ↑↓:移動 Enter:選 Esc:普通'
  },
  'tui.namePrompt.title': {
    ko: '✦ 이름 설정 (Enter:저장 · Esc:취소 · 빈칸:해제)',
    en: '✦ Player Name (Enter:Save · Esc:Cancel · Empty:Clear)',
    ja: '✦ 名前設定 (Enter:保存 · Esc:取消 · 空欄:解除)',
    zh: '✦ 玩家昵称 (Enter:保存 · Esc:取消 · 留空:清除)', 'zh-TW': '✦ 玩家暱稱 (Enter:保存 · Esc:取消 · 留空:清除)'
  },
  'tui.namePrompt.shortTitle': {
    ko: '✦ 이름 (Enter:저장 · Esc:취소)',
    en: '✦ Name (Enter:Save · Esc:Cancel)',
    ja: '✦ 名前 (Enter:保存 · Esc:取消)',
    zh: '✦ 昵称 (Enter:保存 · Esc:取消)', 'zh-TW': '✦ 暱稱 (Enter:保存 · Esc:取消)'
  },
  'tui.namePrompt.placeholder': {
    ko: '부를 이름을 입력해줘... (빈칸=해제)',
    en: 'Type player name... (empty=clear)',
    ja: '呼ぶ名前を入力... (空欄=解除)',
    zh: '输入玩家昵称... (留空=清除)', 'zh-TW': '輸入玩家暱稱... (留空=清除)'
  }
};

/**
 * @param {string} template
 * @param {Record<string, string | number>} [values]
 * @returns {string}
 */
function interpolate(template, values = {}) {
  return template.replace(/\{(\w+)\}/g, (match, name) => {
    const replacement = values[name];
    return replacement !== undefined ? String(replacement) : match;
  });
}

/**
 * Translate a UI key for the specified language.
 * @param {string} language
 * @param {string} key
 * @param {Record<string, string | number>} [values]
 * @returns {string}
 */
export function t(language, key, values = {}) {
  const lang = normalizeLanguage(language);
  const tuiTemplate = TUI_UI_COPY[key]?.[lang] ?? TUI_UI_COPY[key]?.en;
  if (tuiTemplate !== undefined) {
    return interpolate(tuiTemplate, values);
  }
  if (lang === 'ko' && Object.prototype.hasOwnProperty.call(KO_UI_COPY, key)) {
    return interpolate(KO_UI_COPY[key], values);
  }
  return pluginT(lang === 'ko' ? 'en' : lang, key, values);
}

/** @param {number} [now] @returns {import('./types.d.ts').SleepVariant} */
export function getSleepVariant(now = Date.now()) {
  const hour = new Date(now).getHours();
  return hour >= 6 && hour < 18 ? 'nap' : 'doze';
}

/** @param {number} [now] @returns {import('./types.d.ts').IdleTimeSlot} */
export function getIdleTimeSlot(now = Date.now()) {
  const date = new Date(now);
  const mins = date.getHours() * 60 + date.getMinutes();
  if (mins < 60) return 'midnight';
  if (mins < 360) return 'dawn';
  if (mins < 540) return 'morning';
  if (mins < 720) return 'forenoon';
  if (mins < 750) return 'noon';
  if (mins < 840) return 'lunch';
  if (mins < 1080) return 'afternoon';
  if (mins < 1260) return 'evening';
  return 'night';
}

/**
 * Return localized short label for an action pose.
 * @param {string} language
 * @param {import('./types.d.ts').ActionDef | undefined | null} action
 * @param {number} [now]
 * @returns {string}
 */
export function actionLabel(language, action, now = Date.now()) {
  const lang = normalizeLanguage(language);
  if (lang === 'ko') {
    if (action?.id === 'sleeping') return getSleepVariant(now) === 'doze' ? '꾸벅꾸벅' : '낮잠 자는 중';
    return (action?.id ? KO_ACTION_COPY[action.id] : undefined) ?? action?.label ?? '대기 중';
  }
  return pluginActionLabel(lang, action);
}

/**
 * Return localized display name for a quota pool.
 * @param {string} language
 * @param {string} modelName
 * @returns {string}
 */
export function quotaName(language, modelName) {
  const lang = normalizeLanguage(language);
  if (lang === 'ko') return modelName || '기본 모델';
  return pluginQuotaName(lang, modelName);
}

/** @type {Record<string, Record<import('./types.d.ts').SupportedLang, string>>} */
const QUOTA_POOL_LABELS = {
  'gemini:weekly': { ko: 'Gemini·주간', en: 'Gemini·Wk', ja: 'Gemini·週', zh: 'Gemini·周', 'zh-TW': 'Gemini·週' },
  'gemini:5h': { ko: 'Gemini·5h', en: 'Gemini·5h', ja: 'Gemini·5h', zh: 'Gemini·5h', 'zh-TW': 'Gemini·5h' },
  'claude:weekly': { ko: 'Claude·주간', en: 'Claude·Wk', ja: 'Claude·週', zh: 'Claude·周', 'zh-TW': 'Claude·週' },
  'claude:5h': { ko: 'Claude·5h', en: 'Claude·5h', ja: 'Claude·5h', zh: 'Claude·5h', 'zh-TW': 'Claude·5h' }
};

/**
 * Return compact localized label for a canonical quota pool ID.
 * @param {string} language
 * @param {string} poolId
 * @returns {string}
 */
export function quotaPoolLabel(language, poolId) {
  const lang = normalizeLanguage(language);
  return QUOTA_POOL_LABELS[poolId]?.[lang] || poolId;
}

/**
 * Format remaining reset countdown text for a quota pool.
 * @param {string} resetTime
 * @param {number} [now]
 * @param {string} [language]
 * @returns {string | null}
 */
export function formatCountdown(resetTime, now = Date.now(), language = DEFAULT_LANG) {
  const lang = normalizeLanguage(language);
  if (lang !== 'ko') {
    return pluginFormatCountdown(resetTime, now, lang);
  }
  const target = Date.parse(resetTime);
  if (!Number.isFinite(target)) return null;
  const remaining = target - now;
  if (remaining <= 0) return t('ko', 'Reset due');

  const minutes = Math.floor(remaining / 60_000);
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);
  const parts = days
    ? [`${days}일`, `${hours % 24}시간`]
    : [...(hours ? [`${hours}시간`] : []), `${minutes % 60}분`];
  const time = minutes ? parts.join(' ') : '1분 미만';
  return t('ko', 'Resets in {time}', { time });
}

/**
 * Merge built-in plugin quotes with Korean quotes and user custom overrides.
 * @param {string[]} actionIds
 * @param {Partial<import('./types.d.ts').QuoteBook>} builtInEn
 * @param {{
 *   ko: import('./types.d.ts').KoQuoteFile;
 *   zh: Partial<import('./types.d.ts').QuoteBook>;
 *   'zh-TW': Partial<import('./types.d.ts').QuoteBook>;
 *   ja: Partial<import('./types.d.ts').QuoteBook>;
 * }} localized
 * @param {import('./types.d.ts').CustomQuotesFile | null | undefined} custom
 * @param {import('./types.d.ts').PluginQuotesModule['mergeQuotes']} mergeQuotes
 * @param {import('./types.d.ts').PluginQuotesModule['mergeLocalizedQuotes']} mergeLocalizedQuotes
 * @returns {Record<import('./types.d.ts').SupportedLang, import('./types.d.ts').QuoteBook>}
 */
export function mergeQuotesWithKo(actionIds, builtInEn, localized, custom, mergeQuotes, mergeLocalizedQuotes) {
  const base = mergeLocalizedQuotes(
    actionIds,
    builtInEn,
    { zh: localized.zh, ja: localized.ja, 'zh-TW': localized['zh-TW'] },
    custom
  );
  return {
    ...base,
    ko: mergeQuotes(actionIds, localized.ko, custom?.languages?.ko)
  };
}

/**
 * Wrap plugin pet/poke controller to supply non-repeating Korean pout and work-poke lines.
 * @param {import('./types.d.ts').PetPokesController} inner
 * @param {Partial<import('./types.d.ts').KoQuoteFile>} [koQuotes]
 * @param {() => string} [getPlayerName]
 * @param {() => number} [random]
 * @returns {import('./types.d.ts').PetPokesController}
 */
export function wrapPetPokes(inner, koQuotes = {}, getPlayerName = () => '', random = Math.random) {
  /** @type {Record<string, string[] | undefined>} */
  const poutPool = koQuotes?.pout && ('work' in koQuotes.pout || 'idle' in koQuotes.pout)
    ? /** @type {Record<string, string[] | undefined>} */ (koQuotes.pout)
    : {};
  /** @type {Record<string, string[] | undefined>} */
  const workPokePool = koQuotes?.workPoke || {};
  /** @type {Map<string, string>} */
  const lastPicked = new Map();

  /**
   * @param {string} key
   * @param {string | string[] | undefined} pool
   * @returns {string}
   */
  function pickNonRepeating(key, pool) {
    if (typeof pool === 'string') return pool;
    if (!Array.isArray(pool) || pool.length === 0) return '';
    if (pool.length === 1) {
      lastPicked.set(key, pool[0]);
      return pool[0];
    }
    const prev = lastPicked.get(key);
    const candidates = pool.filter(line => line !== prev);
    const chosenPool = candidates.length ? candidates : pool;
    const chosen = chosenPool[Math.floor(random() * chosenPool.length)];
    lastPicked.set(key, chosen);
    return chosen;
  }

  return {
    ...inner,
    react(state, now, language = DEFAULT_LANG, availableActionIds) {
      const lang = normalizeLanguage(language);
      if (lang !== 'ko') {
        return inner.react(state, now, lang, availableActionIds);
      }
      const res = inner.react(state, now, 'en', availableActionIds);
      if (!res) return null;
      const playerName = typeof getPlayerName === 'function' ? getPlayerName() : '';
      if (res.id === 'pout_turn') {
        const reasonKey = res.reason || 'idle';
        const picked = pickNonRepeating(
          `pout:${reasonKey}`,
          poutPool[reasonKey] || poutPool.idle || KO_WORK_POKE.default
        );
        return {
          ...res,
          text: formatPlayerDialogue(picked, playerName)
        };
      }
      if (res.id === 'sweat' && res.text !== undefined) {
        const picked = pickNonRepeating(
          `workPoke:${state}`,
          workPokePool[state] || workPokePool.default || KO_WORK_POKE[state] || KO_WORK_POKE.default
        );
        return {
          ...res,
          text: formatPlayerDialogue(picked, playerName)
        };
      }
      return res;
    }
  };
}
