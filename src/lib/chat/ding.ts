// A short, soft "ding" for a due reminder, made with WebAudio (no sound file to ship). Two sine partials with
// a quick attack and a ~0.9 s decay, a little like a small bell. Quiet on purpose: Aura is on the desktop
// all day, she should not startle anyone.

let ctx: AudioContext | null = null;

/** Plays the ding; never throws (no audio device, blocked autoplay → silence). */
export async function playDing(volume = 0.18): Promise<void> {
  try {
    const AC: typeof AudioContext | undefined = typeof window === 'undefined' ? undefined : window.AudioContext;
    if (!AC) return;
    ctx ??= new AC();
    if (ctx.state === 'suspended') await ctx.resume();
    const t0 = ctx.currentTime + 0.01;
    const out = ctx.createGain();
    out.gain.value = volume;
    out.connect(ctx.destination);
    // [frequency Hz, relative level, decay s]
    const partials: Array<[number, number, number]> = [
      [1318.5, 1, 0.9], // E6
      [1975.5, 0.35, 0.5], // B6
    ];
    for (const [freq, level, decay] of partials) {
      const osc = ctx.createOscillator();
      const env = ctx.createGain();
      osc.type = 'sine';
      osc.frequency.value = freq;
      env.gain.setValueAtTime(0.0001, t0);
      env.gain.exponentialRampToValueAtTime(level, t0 + 0.012);
      env.gain.exponentialRampToValueAtTime(0.0001, t0 + decay);
      osc.connect(env).connect(out);
      osc.start(t0);
      osc.stop(t0 + decay + 0.05);
    }
  } catch (e) {
    console.warn('[aura] ding failed', e);
  }
}
