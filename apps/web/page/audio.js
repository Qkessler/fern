// The sounds desktop_common::sound plays, as WAV bytes.
const STALE_AFTER_MS = 500;

let context;
let loop;

async function play(wav, repeat) {
  context ??= new AudioContext();
  const bytes = wav.slice().buffer;
  await context.resume();
  const source = context.createBufferSource();
  source.buffer = await context.decodeAudioData(bytes);
  source.loop = repeat;
  source.connect(context.destination);
  return source;
}

function stopLoop() {
  loop?.then((source) => source.stop()).catch(() => {});
  loop = undefined;
}

window.__fernAudio = {
  playOnce(wav) {
    // Until the first tap the browser holds sounds back, and then they would all play at once.
    const requested = performance.now();
    play(wav, false)
      .then((source) => {
        if (performance.now() - requested < STALE_AFTER_MS) source.start();
      })
      .catch(console.warn);
  },
  playLoop(wav) {
    stopLoop();
    loop = play(wav, true).then((source) => {
      source.start();
      return source;
    });
    loop.catch(console.warn);
  },
  stopLoop,
};
