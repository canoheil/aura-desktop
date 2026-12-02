// Counts Aura's prompt blocks in real tokenizers. Blocks come from ```text prompt:<name> fences in docs/CHARACTER.md.
// Usage: cd tools/prompt_budget && npm install && node count.mjs [num_ctx=4096]
import fs from 'node:fs';
const here = new URL('.', import.meta.url);
const md = fs.readFileSync(new URL('../../docs/CHARACTER.md', here), 'utf8');
const S = JSON.parse(fs.readFileSync(new URL('samples.json', here)));
const tools = JSON.parse(fs.readFileSync(new URL('tools.json', here)));
const numCtx = Number(process.argv[2] ?? 4096);

const blocks = {};
for (const m of md.matchAll(/```text prompt:(\w+)\n([\s\S]*?)```/g)) blocks[m[1]] = m[2].trim();
const fill = (t, v = S.vars) => t.replace(/\{(\w+)\}/g, (_, k) => v[k] ?? `{${k}}`);

// Qwen-style tool wrapper text that chat templates add around the schemas (~same size elsewhere).
const toolWrapper = '# Tools\n\nYou may call one or more functions to assist with the user query.\n\nYou are provided with function signatures within <tools></tools> XML tags:\n<tools>\n</tools>\n\nFor each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:\n<tool_call>\n{"name": <function-name>, "arguments": <args-json-object>}\n</tool_call>';

const parts = {
  'core': fill(blocks.core ?? ''),
  'extended (>=8k)': fill(blocks.extended ?? ''),
  'relationship': fill(blocks.relationship ?? ''),
  'memory (EN facts)': fill(blocks.memory ?? ''),
  'memory (FA facts)': fill(blocks.memory ?? '', { ...S.vars, facts: S.facts_fa }),
  'turn context': fill(blocks.turn ?? ''),
  'tools: all 6': tools.map(t => JSON.stringify(t)).join('\n') + '\n' + toolWrapper,
  'tools: 1 (router hit)': JSON.stringify(tools[0]) + '\n' + toolWrapper,
  'exchange FA': S.exchange_fa.join('\n'),
  'exchange EN': S.exchange_en.join('\n'),
};
const missing = ['core', 'relationship', 'memory', 'turn'].filter(b => !blocks[b]);
if (missing.length) console.warn('missing prompt blocks in CHARACTER.md:', missing.join(', '));

const tok = {
  Qwen3: (await import('@lenml/tokenizer-qwen3')).fromPreTrained(),
  Gemma3: (await import('@lenml/tokenizer-gemma3')).fromPreTrained(),
  'Llama3.1': (await import('@lenml/tokenizer-llama3_1')).fromPreTrained(),
};
const PER_MSG = 5; // role markers per message in chat templates
const count = (t, s) => (s ? t.encode(s, { add_special_tokens: false }).length : 0);
const table = Object.entries(parts).map(([k, v]) => [k, v.length, ...Object.values(tok).map(t => count(t, v))]);

const pad = (r, w = [24, 7, 9, 9, 9]) => r.map((c, i) => String(c).padEnd(w[i] ?? 9)).join('');
console.log(pad(['block', 'chars', ...Object.keys(tok)]));
for (const r of table) console.log(pad(r));

const get = (name, i) => table.find(r => r[0] === name)[2 + i];
console.log(`\nbudget @ num_ctx=${numCtx}  (reply reserve 200 = chat mode, safety 10%)`);
Object.keys(tok).forEach((name, i) => {
  const sys = get('core', i) + get('relationship', i) + get('memory (EN facts)', i) + (numCtx >= 8192 ? get('extended (>=8k)', i) : 0) + PER_MSG;
  const avail = Math.floor(numCtx * 0.9) - 200 - sys - get('turn context', i);
  const ex = get('exchange FA', i) + 2 * PER_MSG;
  const noTools = avail, oneTool = avail - get('tools: 1 (router hit)', i), allTools = avail - get('tools: all 6', i);
  console.log(`${name.padEnd(9)} system ${sys}  | history left: no tools ${noTools} (~${Math.floor(noTools / ex)} FA exchanges), 1 tool ${oneTool}, all tools ${allTools} (~${Math.floor(allTools / ex)})`);
});
