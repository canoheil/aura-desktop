// Inline tags in Aura's replies (docs/CHARACTER.md, "احساسات و انیمیشن‌ها"): [[emo:smile]], [[act:wave]]
// (and the retired [[aff:+1]], still stripped if a model writes it). They are removed from the displayed
// text and returned separately. Small local models get
// the format wrong, so these all count as tags too: [emo:smile], [[smile]], [[emo: Smile ]].
//
// TagStream works on streamed deltas: a tag split across deltas ("[[emo:sm" + "ile]]") is held back until it
// is complete, so a half tag never flashes in the bubble.

export interface Tag {
  /** 'emo' | 'act' | 'aff' | other text before ':' | 'emo' for a bare known emotion | '' for unknown. */
  kind: string;
  value: string;
}

export const EMOTIONS = ['neutral', 'smile', 'happy', 'smirk', 'wink', 'surprised', 'sad', 'annoyed', 'shy', 'sleepy', 'thinking'] as const;
export type Emotion = (typeof EMOTIONS)[number];

const MAX_TAG = 48;
// [[anything without brackets/newlines]]  |  [emo|act|aff : value]
// The single-bracket form must not start right after a "[": in a streamed "[[emo:happy]" (second "]" not
// here yet) it would otherwise match "[emo:happy]" and leak the first "[".
const TAG_RE = new RegExp(String.raw`\[\[([^\[\]\n]{0,${MAX_TAG}})\]\]|(?<!\[)\[\s*(emo|act|aff)\s*:\s*([^\[\]\n]{1,24})\]`, 'gi');
/** A possibly unfinished tag at the very end of the text. */
const PARTIAL_RE = new RegExp(String.raw`\[(?:\[[^\[\]\n]{0,${MAX_TAG}}\]?|\s*(?:e|em|emo|a|ac|act|af|aff)?\s*(?::[^\[\]\n]{0,24})?)$`, 'i');

function parseInner(inner: string): Tag {
  const s = inner.trim().toLowerCase();
  const i = s.indexOf(':');
  if (i >= 0) return { kind: s.slice(0, i).trim(), value: s.slice(i + 1).trim() };
  if ((EMOTIONS as readonly string[]).includes(s)) return { kind: 'emo', value: s };
  if (s === 'wave') return { kind: 'act', value: s };
  return { kind: '', value: s };
}

/** Marks where a tag was removed (lets tidy() drop the space it leaves before punctuation). */
const CUT = '\u0000';
/** Punctuation that never follows a space when a tag was cut out right before it. */
const CLOSING = /^[.,!?;:،؛؟…)»]$/u;

/** Replaces every complete tag with CUT. */
function extract(text: string, tags: Tag[]): string {
  return text.replace(TAG_RE, (_m, inner: string | undefined, kind: string | undefined, value: string | undefined) => {
    tags.push(inner !== undefined ? parseInner(inner) : { kind: kind!.toLowerCase(), value: value!.trim().toLowerCase() });
    return CUT;
  });
}

export interface Parsed {
  text: string;
  tags: Tag[];
}

export class TagStream {
  private pending = '';
  /** Last char emitted. */
  private last = '';
  private started = false;
  /** A space seen but not emitted yet: the next char decides (dropped before a newline, the end, or
   * punctuation right after a removed tag). */
  private space = false;
  private cutSinceSpace = false;

  push(delta: string): Parsed {
    const tags: Tag[] = [];
    let text = extract(this.pending + delta, tags);
    this.pending = '';
    const partial = PARTIAL_RE.exec(text);
    if (partial) {
      this.pending = partial[0];
      text = text.slice(0, partial.index);
    }
    return { text: this.tidy(text), tags };
  }

  /** End of the reply: an unfinished tag is dropped, a lone "[" is kept as text; trailing space dropped. */
  flush(): Parsed {
    const rest = this.pending;
    this.pending = '';
    const keep = rest.startsWith('[[') || /^\[\s*(emo|act|aff)\s*:/i.test(rest) ? '' : rest;
    const text = this.tidy(keep);
    this.space = false;
    return { text, tags: [] };
  }

  private tidy(text: string): string {
    let out = '';
    for (const ch of text) {
      if (ch === CUT) {
        this.cutSinceSpace = true;
        continue;
      }
      if (ch === ' ' || ch === '\t') {
        if (this.started && this.last !== '\n' && !this.space) {
          this.space = true;
          this.cutSinceSpace = false;
        }
        continue;
      }
      if (ch === '\n') {
        if (!this.started) continue; // leading newline
        this.space = false; // no space before a line break
      } else if (this.space && !(this.cutSinceSpace && CLOSING.test(ch))) {
        out += ' ';
      }
      this.space = false;
      out += ch;
      this.last = ch;
      this.started = true;
    }
    return out;
  }
}

/** Whole text at once (history panel, stored replies). */
export function stripTags(text: string): Parsed {
  const s = new TagStream();
  const a = s.push(text);
  const b = s.flush();
  return { text: (a.text + b.text).trimEnd(), tags: a.tags };
}
