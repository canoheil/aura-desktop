// Browser-only stand-in for the settings commands (vite dev / live preview). `?mock=` picks a scenario,
// comma-separated:
//   setup    → first run (setup screen)        offline → Ollama never answers
//   empty    → no model installed yet          slow    → slow model (personality test)
import type { AiStatus } from './chat';
import type { AiSettings, ModelCaps, ModelInfo, ProbeEvent, PullEvent, Settings, SettingsPatch } from './settings';
import { MAX_NOTES, MAX_USER_NAME } from './settings';

const flags = new Set(
  (typeof location === 'undefined' ? '' : (new URLSearchParams(location.search).get('mock') ?? ''))
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean),
);

const GB = 1024 ** 3;

const DEFAULT_AI: AiSettings = {
  provider: 'ollama',
  baseUrl: 'http://127.0.0.1:11434',
  model: '',
  numCtx: 8192,
  keepAlive: '30m',
  think: false,
  temperature: 0.8,
  reply: { chat: { softSentences: 3, softChars: 300, numPredict: 200 }, detail: { softSentences: 0, softChars: 1200, numPredict: 600 } },
  timeoutSecs: 120,
};

const CAPS: Record<string, ModelCaps> = {
  'gemma4:e2b': { capabilities: ['completion', 'vision', 'tools', 'thinking'], contextLength: 131072 },
  'gemma4:e4b': { capabilities: ['completion', 'vision', 'tools', 'thinking'], contextLength: 131072 },
  'gemma3:4b': { capabilities: ['completion', 'vision'], contextLength: 131072 },
  'qwen3:4b': { capabilities: ['completion', 'tools', 'thinking'], contextLength: 40960 },
};

const sleep = (ms: number, signal?: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const t = setTimeout(resolve, ms);
    signal?.addEventListener('abort', () => {
      clearTimeout(t);
      reject(new DOMException('cancelled', 'AbortError'));
    });
  });

function normalize(url: string): string {
  let s = url.trim().replace(/\/+$/, '');
  if (!s) return DEFAULT_AI.baseUrl;
  s = s.replace(/\/api$/, '');
  return s.includes('://') ? s : `http://${s}`;
}

class SettingsMock {
  private settings: Settings = {
    version: 1,
    scale: 1,
    alwaysOnTop: true,
    position: null,
    ai: { ...DEFAULT_AI, model: flags.has('setup') || flags.has('empty') ? '' : 'gemma4:e2b' },
    persona: { userName: '', notes: '' },
    tools: { permissions: {} },
    firstRunDone: !flags.has('setup'),
  };
  private installed: ModelInfo[] = flags.has('empty')
    ? []
    : [
        { name: 'gemma4:e2b', size: 7.2 * GB, family: 'gemma4', parameterSize: '5.1B', quantization: 'Q4_K_M' },
        { name: 'gemma3:4b', size: 3.3 * GB, family: 'gemma3', parameterSize: '4.3B', quantization: 'Q4_K_M' },
        { name: 'qwen3:4b', size: 2.5 * GB, family: 'qwen3', parameterSize: '4.0B', quantization: 'Q4_K_M' },
      ];
  private pulling: AbortController | null = null;
  private probing: AbortController | null = null;

  async get(): Promise<Settings> {
    await sleep(60);
    return structuredClone(this.settings);
  }

  async set(patch: SettingsPatch): Promise<Settings> {
    await sleep(120);
    if (patch.ai) this.settings.ai = { ...structuredClone(patch.ai), baseUrl: normalize(patch.ai.baseUrl) };
    if (patch.persona) {
      const notes = patch.persona.notes.replace(/\r\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
      this.settings.persona = { userName: patch.persona.userName.trim().slice(0, MAX_USER_NAME), notes: [...notes].slice(0, MAX_NOTES).join('').trimEnd() };
    }
    if (patch.tools) this.settings.tools = structuredClone(patch.tools);
    if (patch.firstRunDone !== undefined) this.settings.firstRunDone = patch.firstRunDone;
    return structuredClone(this.settings);
  }

  async status(baseUrl?: string): Promise<AiStatus> {
    await sleep(500);
    const url = normalize(baseUrl ?? this.settings.ai.baseUrl);
    if (flags.has('offline')) {
      return { reachable: false, version: null, baseUrl: url, model: this.settings.ai.model, error: { kind: 'unreachable', message: `error sending request for url (${url}/api/version)` } };
    }
    return { reachable: true, version: '0.40.19', baseUrl: url, model: this.settings.ai.model, error: null };
  }

  async models(): Promise<ModelInfo[]> {
    await sleep(250);
    if (flags.has('offline')) throw { kind: 'unreachable', message: 'connection refused' };
    return structuredClone(this.installed);
  }

  async caps(model: string): Promise<ModelCaps> {
    await sleep(200);
    const caps = CAPS[model];
    if (!caps || !this.installed.some((m) => m.name === model)) throw { kind: 'model_missing', message: `model '${model}' not found` };
    return structuredClone(caps);
  }

  async pull(model: string, emit: (e: PullEvent) => void): Promise<void> {
    this.pulling?.abort();
    const ctl = new AbortController();
    this.pulling = ctl;
    void (async () => {
      try {
        emit({ type: 'progress', phase: 'manifest', status: 'pulling manifest', completed: 0, total: 0 });
        await sleep(600, ctl.signal);
        if (!/^(gemma|qwen|llama)/.test(model)) {
          emit({ type: 'error', kind: 'model_missing', message: 'pull model manifest: file does not exist' });
          return;
        }
        const total = (model.includes('e4b') ? 9.6 : 7.2) * GB;
        for (let done = 0; done < total; done += total / 60) {
          emit({ type: 'progress', phase: 'downloading', status: 'pulling 4e30e2665218', completed: Math.round(done), total: Math.round(total) });
          await sleep(120, ctl.signal);
        }
        emit({ type: 'progress', phase: 'verifying', status: 'verifying sha256 digest', completed: total, total });
        await sleep(700, ctl.signal);
        emit({ type: 'progress', phase: 'writing', status: 'writing manifest', completed: total, total });
        await sleep(300, ctl.signal);
        emit({ type: 'progress', phase: 'success', status: 'success', completed: total, total });
        if (!this.installed.some((m) => m.name === model)) {
          this.installed.push({ name: model, size: total, family: model.split(':')[0], parameterSize: null, quantization: 'Q4_K_M' });
        }
        emit({ type: 'done', model });
      } catch {
        emit({ type: 'error', kind: 'cancelled', message: 'cancelled' });
      }
    })();
  }

  async pullCancel(): Promise<void> {
    this.pulling?.abort();
  }

  async probe(emit: (e: ProbeEvent) => void): Promise<void> {
    this.probing?.abort();
    const ctl = new AbortController();
    this.probing = ctl;
    const model = this.settings.ai.model || this.installed[0]?.name || '';
    const slow = flags.has('slow');
    void (async () => {
      try {
        await sleep(300, ctl.signal);
        if (!model) return emit({ type: 'error', kind: 'model_missing', message: 'no models installed' });
        const caps = CAPS[model];
        emit({
          type: 'start',
          model,
          numCtx: Math.min(this.settings.ai.numCtx, caps?.contextLength ?? Infinity),
          capsKnown: !!caps,
          tools: !!caps?.capabilities.includes('tools'),
          thinking: !!caps?.capabilities.includes('thinking'),
          vision: !!caps?.capabilities.includes('vision'),
          contextLength: caps?.contextLength ?? null,
        });
        const samples = [
          { lang: 'fa' as const, prompt: 'سلام! امروز چطوری؟ چه خبر؟', words: ['[[emo:smile]] ', '[[act:wave]] ', 'سلام! ', 'خوبم، ', 'تو ', 'چطوری؟ ', 'باز ', 'تا ', 'دیروقت ', 'بیدار ', 'بودی؟'], tag: 'exact' as const },
          {
            lang: 'en' as const,
            prompt: 'Hey, long day. What are you up to?',
            words: model.startsWith('gemma3') ? ['Not ', 'much. ', 'Just ', 'here ', 'with ', 'you.'] : ['[[emo:smirk]] ', 'Waiting ', 'for ', 'you, ', 'obviously. ', 'Rough ', 'day?'],
            tag: model.startsWith('gemma3') ? ('missing' as const) : ('exact' as const),
          },
          {
            lang: 'fa' as const,
            prompt: 'به نظرت برای یادگیری برنامه‌نویسی از کجا شروع کنم؟',
            words: ['[[emo:thinking]] ', 'با ', 'پایتون. ', 'ساده‌ست ', 'و ', 'زود ', 'نتیجه ', 'می‌بینی. ', 'یه ', 'پروژه ', 'کوچیک ', 'هم ', 'از ', 'همین ', 'هفته ', 'شروع ', 'کن.'],
            tag: 'exact' as const,
            end: 'soft_stop' as const,
          },
        ];
        for (const s of samples) {
          emit({ type: 'sample_start', lang: s.lang, prompt: s.prompt });
          const first = slow ? 6500 : 900;
          await sleep(first, ctl.signal);
          const per = slow ? 260 : 45;
          for (const w of s.words) {
            emit({ type: 'delta', lang: s.lang, text: w });
            await sleep(per, ctl.signal);
          }
          const tokens = s.words.length * 2;
          const totalMs = first + per * s.words.length;
          emit({
            type: 'sample_done',
            sample: {
              lang: s.lang,
              prompt: s.prompt,
              reply: s.words.join(''),
              firstTokenMs: first,
              totalMs,
              tokens,
              tokensPerSec: ((tokens - 1) * 1000) / (per * s.words.length),
              end: ('end' in s && s.end) || 'stop',
              tag: s.tag,
              thought: false,
            },
          });
        }
        emit({ type: 'done' });
      } catch {
        emit({ type: 'error', kind: 'cancelled', message: 'cancelled' });
      }
    })();
  }

  async probeCancel(): Promise<void> {
    this.probing?.abort();
  }
}

export const settingsMock = new SettingsMock();
