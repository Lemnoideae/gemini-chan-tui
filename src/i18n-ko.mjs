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
export const SUPPORTED_LANGS = ['ko', 'en', 'ja', 'zh'];
/** @type {import('./types.d.ts').SupportedLang} */
export const DEFAULT_LANG = 'ko';

/**
 * Normalize a locale tag into a supported TUI language code.
 * @param {string | undefined | null} lang
 * @returns {import('./types.d.ts').SupportedLang}
 */
export function normalizeLanguage(lang) {
  const normalized = String(lang || '').trim().toLowerCase().split(/[-_]/)[0];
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
  sweat: '막판 스퍼트',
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
  pout_turn: '삐짐 모드'
};

/** @type {Record<string, string>} */
export const KO_WORK_POKE = {
  thinking: '쉿, 지금 생각 중이라냥!',
  coding: '지금 코딩 중이야, 찌르지 마~',
  reading: '여기 집중해서 읽고 있다냥…',
  running: '실행 중이야! 잠깐만 기다려~',
  searching: '탐정 모드 방해 금지다냥!',
  sweat: '막판 스퍼트 중! 손 치워~',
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
    zh: '  (气泡已关闭 — 按 b 开启)'
  },
  'tui.ctxWaiting': {
    ko: 'CTX   agy 턴 대기 중...',
    en: 'CTX   waiting for agy turn...',
    ja: 'CTX   agy ターン待機中...',
    zh: 'CTX   等待 agy 回合...'
  },
  'tui.quotaWaiting': {
    ko: 'Quota statusLine 대기 중...',
    en: 'Quota waiting for statusLine...',
    ja: 'Quota statusLine 待機中...',
    zh: 'Quota 等待 statusLine...'
  },
  'tui.quotaLabel': {
    ko: 'Quota',
    en: 'Quota',
    ja: 'Quota',
    zh: 'Quota'
  },
  'tui.tooSmall': {
    ko: '패인이 너무 작아요',
    en: 'Pane too small',
    ja: 'ペインが小さすぎます',
    zh: '窗格太小'
  },
  'tui.hint.wide': {
    ko: 'Alt+A:렌더  s/0-4:크기  p:쓰다듬기  f:간식  m:고정  a:자동  n:이름  l:언어  ?:도움말  q:종료',
    en: 'Alt+A:renderer  s/0-4:scale  p:pet  t:poke  f:feed  m:pin  a:auto  n:name  l:lang  b:bubbles  ?:help  q:quit',
    ja: 'Alt+A:描画  s/0-4:サイズ  p:なでる  f:おやつ  m:固定  a:自動  n:名前  l:言語  ?:ヘルプ  q:終了',
    zh: 'Alt+A:渲染  s/0-4:大小  p:抚摸  f:喂食  m:固定  a:自动  n:昵称  l:语言  ?:帮助  q:退出'
  },
  'tui.hint.narrow': {
    ko: 'Alt+A:렌더 p:쓰담 l:언어 ?:도움 q:종료',
    en: 'Alt+A:render p:pet l:lang ?:help q:quit',
    ja: 'Alt+A:描画 p:なで l:言語 ?:Help q:終了',
    zh: 'Alt+A:渲染 p:抚摸 l:语言 ?:帮助 q:退出'
  },
  'tui.help.title': {
    ko: 'Gemini-chan TUI 단축키',
    en: 'Gemini-chan TUI Controls',
    ja: 'Gemini-chan TUI 操作キー',
    zh: 'Gemini-chan TUI 快捷键'
  },
  'tui.help.renderer': {
    ko: 'Alt+A      Kitty / Halfblock 전환',
    en: 'Alt+A      Switch Kitty / Halfblock',
    ja: 'Alt+A      Kitty / Halfblock 切替',
    zh: 'Alt+A      切换 Kitty / Halfblock'
  },
  'tui.help.scale': {
    ko: 's / 0–4    크기 순환 / 자동·1~4배',
    en: 's / 0–4    Cycle scale / fit and 1x–4x',
    ja: 's / 0–4    サイズ切替 / 自動・1〜4倍',
    zh: 's / 0–4    切换大小 / 自动及1–4倍'
  },
  'tui.help.pet': {
    ko: 'p / Space  쓰다듬기 (머리 쓰담)',
    en: 'p / Space  Pet (head pat)',
    ja: 'p / Space  なでる (頭なで)',
    zh: 'p / Space  抚摸 (摸头)'
  },
  'tui.help.poke': {
    ko: 't          작업 중 콕 찌르기',
    en: 't          Poke while working',
    ja: 't          作業中につつく',
    zh: 't          工作中戳一戳'
  },
  'tui.help.feed': {
    ko: 'f          토큰 간식 주기',
    en: 'f          Feed token snacks',
    ja: 'f          トークンおやつ',
    zh: 'f          喂 Token 零食'
  },
  'tui.help.pin': {
    ko: 'm / ] / [  다음 / 이전 포즈 고정',
    en: 'm / ] / [  Cycle pinned pose',
    ja: 'm / ] / [  前後のポーズ固定',
    zh: 'm / ] / [  切换固定动作'
  },
  'tui.help.auto': {
    ko: 'a          자동 모드 복귀',
    en: 'a          Auto mode (follow agent)',
    ja: 'a          自動モードに戻る',
    zh: 'a          恢复自动跟随'
  },
  'tui.help.lang': {
    ko: 'l          언어 순환 (KO/EN/JA/ZH)',
    en: 'l          Language (KO/EN/JA/ZH)',
    ja: 'l          言語切替 (KO/EN/JA/ZH)',
    zh: 'l          切换语言 (KO/EN/JA/ZH)'
  },
  'tui.help.name': {
    ko: 'n          플레이어 이름 설정',
    en: 'n          Set player name',
    ja: 'n          プレイヤー名を設定',
    zh: 'n          设置玩家昵称'
  },
  'tui.help.bubbles': {
    ko: 'b          말풍선 켜기 / 끄기',
    en: 'b          Toggle speech bubbles',
    ja: 'b          吹き出しオン/オフ',
    zh: 'b          开关气泡'
  },
  'tui.help.help': {
    ko: '?          이 도움말 닫기',
    en: '?          Close this help',
    ja: '?          このヘルプを閉じる',
    zh: '?          关闭此帮助'
  },
  'tui.help.quit': {
    ko: 'q / Ctrl+C 종료',
    en: 'q / Ctrl+C Quit',
    ja: 'q / Ctrl+C 終了',
    zh: 'q / Ctrl+C 退出'
  },
  'tui.namePrompt.title': {
    ko: '✦ 이름 설정 (Enter:저장 · Esc:취소 · 빈칸:해제)',
    en: '✦ Player Name (Enter:Save · Esc:Cancel · Empty:Clear)',
    ja: '✦ 名前設定 (Enter:保存 · Esc:取消 · 空欄:解除)',
    zh: '✦ 玩家昵称 (Enter:保存 · Esc:取消 · 留空:清除)'
  },
  'tui.namePrompt.shortTitle': {
    ko: '✦ 이름 (Enter:저장 · Esc:취소)',
    en: '✦ Name (Enter:Save · Esc:Cancel)',
    ja: '✦ 名前 (Enter:保存 · Esc:取消)',
    zh: '✦ 昵称 (Enter:保存 · Esc:取消)'
  },
  'tui.namePrompt.placeholder': {
    ko: '부를 이름을 입력해줘... (빈칸=해제)',
    en: 'Type player name... (empty=clear)',
    ja: '呼ぶ名前を入力... (空欄=解除)',
    zh: '输入玩家昵称... (留空=清除)'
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

/**
 * Return localized short label for an action pose.
 * @param {string} language
 * @param {import('./types.d.ts').ActionDef | undefined | null} action
 * @returns {string}
 */
export function actionLabel(language, action) {
  const lang = normalizeLanguage(language);
  if (lang === 'ko') {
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
    { zh: localized.zh, ja: localized.ja },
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
    react(state, now, language = DEFAULT_LANG) {
      const lang = normalizeLanguage(language);
      if (lang !== 'ko') {
        return inner.react(state, now, lang);
      }
      const res = inner.react(state, now, 'en');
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
