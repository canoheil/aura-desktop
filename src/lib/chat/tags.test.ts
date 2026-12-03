import { describe, expect, it } from 'vitest';
import { stripTags, TagStream, type Tag } from './tags';

/** Feeds `chunks` through one TagStream, like a streamed reply. */
function stream(chunks: string[]): { text: string; tags: Tag[] } {
  const s = new TagStream();
  let text = '';
  const tags: Tag[] = [];
  for (const c of chunks) {
    const p = s.push(c);
    text += p.text;
    tags.push(...p.tags);
  }
  text += s.flush().text;
  return { text, tags };
}

describe('stripTags', () => {
  it('removes the standard tags and returns them in order', () => {
    const r = stripTags('[[emo:smile]] سلام! چطوری؟ [[act:wave]] [[aff:+1]]');
    expect(r.text).toBe('سلام! چطوری؟');
    expect(r.tags).toEqual([
      { kind: 'emo', value: 'smile' },
      { kind: 'act', value: 'wave' },
      { kind: 'aff', value: '+1' },
    ]);
  });

  it('accepts the malformed forms small models produce', () => {
    expect(stripTags('[emo:happy] Hi').tags).toEqual([{ kind: 'emo', value: 'happy' }]);
    expect(stripTags('[ EMO : Sad ] Hi').tags).toEqual([{ kind: 'emo', value: 'sad' }]);
    expect(stripTags('[[smile]] Hi').tags).toEqual([{ kind: 'emo', value: 'smile' }]);
    expect(stripTags('[[wave]] Hi').tags).toEqual([{ kind: 'act', value: 'wave' }]);
    expect(stripTags('[[emo: Smile ]] Hi').tags).toEqual([{ kind: 'emo', value: 'smile' }]);
    expect(stripTags('Hi [[sparkles]]').tags).toEqual([{ kind: '', value: 'sparkles' }]);
    expect(stripTags('[[emo:smile]] Hi [emo:wink]').text).toBe('Hi');
  });

  it('leaves ordinary brackets alone', () => {
    expect(stripTags('see [1] and [this]').text).toBe('see [1] and [this]');
    expect(stripTags('array[0] = 1').text).toBe('array[0] = 1');
    expect(stripTags('ends with [').text).toBe('ends with [');
  });

  it('collapses the space a removed tag leaves, also before punctuation', () => {
    expect(stripTags('Nice [[emo:smile]] to see you').text).toBe('Nice to see you');
    expect(stripTags('خوبم [[emo:happy]].').text).toBe('خوبم.');
    expect(stripTags('Really [[emo:smirk]]?').text).toBe('Really?');
    expect(stripTags('Hi :)').text).toBe('Hi :)');
    expect(stripTags('a  b').text).toBe('a b');
  });

  it('drops leading whitespace and space before line breaks, keeps line breaks', () => {
    expect(stripTags('[[emo:smile]]\n  Hello [[emo:wink]]\nworld').text).toBe('Hello\nworld');
  });
});

describe('TagStream', () => {
  it('holds back a tag split across chunks', () => {
    const s = new TagStream();
    expect(s.push('Hello [[emo:sm')).toEqual({ text: 'Hello', tags: [] });
    expect(s.push('ile]] there')).toEqual({ text: ' there', tags: [{ kind: 'emo', value: 'smile' }] });
  });

  it('never shows half a tag, whatever the chunking', () => {
    const reply = '[[emo:happy]] سلام داش! [[act:wave]] امروز چطوری؟ [emo:wink]';
    const expected = stripTags(reply);
    for (let size = 1; size <= 6; size++) {
      const chunks: string[] = [];
      for (let i = 0; i < reply.length; i += size) chunks.push(reply.slice(i, i + size));
      const s = new TagStream();
      let text = '';
      for (const c of chunks) {
        const p = s.push(c);
        expect(p.text).not.toMatch(/\[|\]/);
        text += p.text;
      }
      text += s.flush().text;
      expect(text).toBe(expected.text);
    }
  });

  it('waits for the second closing bracket of a [[tag]]', () => {
    const s = new TagStream();
    expect(s.push('Hi [[emo:happy]').text).toBe('Hi');
    expect(s.push('] there')).toEqual({ text: ' there', tags: [{ kind: 'emo', value: 'happy' }] });
  });

  it('gives up on an unfinished tag at the end, but keeps a lone bracket', () => {
    expect(stream(['Bye [[emo:sm']).text).toBe('Bye');
    expect(stream(['Bye [emo:']).text).toBe('Bye');
    expect(stream(['Look [', '1] here']).text).toBe('Look [1] here');
    expect(stream(['x[']).text).toBe('x[');
  });

  it('keeps a space that turns out to be between words', () => {
    expect(stream(['Hello ', 'world']).text).toBe('Hello world');
    expect(stream(['Hello', ' ', '', 'world ']).text).toBe('Hello world');
  });
});
