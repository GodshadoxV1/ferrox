
// Ambiances : sons synthétisés, sans aucun fichier. Vit dans la barre d'outils, qui ne se ferme jamais.
(() => {
  let context, master;
  const playing = new Map(), noises = {};
  const start = () => {
    if (!context) {
      context = new AudioContext();
      master = context.createGain();
      // Plusieurs sons à fond ne doivent pas saturer.
      master.connect(context.createDynamicsCompressor()).connect(context.destination);
    }
    context.resume();
  };
  const random = (from, to) => from + Math.random() * (to - from);

  // Bruit de 12 s ; sa fin est fondue dans son début, pour une boucle sans claquement.
  const noise = (brown) => noises[brown] ??= (() => {
    const rate = context.sampleRate, size = 12 * rate, fade = rate;
    const buffer = context.createBuffer(2, size, rate);
    for (let side = 0; side < 2; side++) {
      const raw = new Float32Array(size + fade);
      let last = 0;
      for (let i = 0; i < raw.length; i++) {
        const white = Math.random() * 2 - 1;
        last = (last + .02 * white) / 1.02;
        raw[i] = brown ? last * 3.5 : white * .5;
      }
      const data = buffer.getChannelData(side);
      for (let i = 0; i < size; i++) {
        const t = i / fade;
        data[i] = t < 1 ? raw[i] * Math.sqrt(t) + raw[size + i] * Math.sqrt(1 - t) : raw[i];
      }
    }
    return buffer;
  })();

  // Chaque son est une fonction de `kit` : ce qu'elle crée s'arrête avec lui.
  const kit = () => {
    const out = context.createGain(), sources = [];
    let timer, over = false;
    out.gain.value = 0;
    out.connect(master);
    const run = (node) => { node.start(); sources.push(node); return node; };
    const chain = (first, ...nodes) => { nodes.reduce((a, b) => (a.connect(b), b), first); return nodes.at(-1); };
    const gain = (value) => { const node = context.createGain(); node.gain.value = value; return node; };
    const filter = (type, frequency, Q = .7) => {
      const node = context.createBiquadFilter();
      node.type = type; node.frequency.value = frequency; node.Q.value = Q;
      return node;
    };
    const hiss = (brown, ...nodes) => {
      const source = context.createBufferSource();
      source.buffer = noise(brown); source.loop = true;
      source.start(0, random(0, 10)); sources.push(source);
      return chain(source, ...nodes, out);
    };
    // Variation lente et régulière d'un paramètre.
    const sway = (param, seconds, depth) => {
      const wave = context.createOscillator(), amount = gain(depth);
      wave.frequency.value = 1 / seconds;
      wave.connect(amount).connect(param);
      run(wave);
    };
    const every = (from, to, action) => {
      const next = () => { timer = setTimeout(() => { if (!over) { action(); next(); } }, random(from, to)); };
      next();
    };
    // Une bouffée de bruit : craquement, tonnerre.
    const burst = (brown, level, attack, length, ...nodes) => {
      const source = context.createBufferSource(), shape = gain(0), now = context.currentTime;
      source.buffer = noise(brown);
      shape.gain.linearRampToValueAtTime(level, now + attack);
      shape.gain.exponentialRampToValueAtTime(.0001, now + attack + length);
      chain(source, ...nodes, shape, out);
      source.start(now, random(0, 6), attack + length + .1);
    };
    return { out, gain, filter, hiss, sway, every, burst, run, chain,
      stop: () => { over = true; clearTimeout(timer); sources.forEach((s) => s.stop()); out.disconnect(); } };
  };
  const rain = (k, level) => {
    k.hiss(false, k.filter("highpass", 1100), k.filter("lowpass", 8500), k.gain(.34 * level));
    k.hiss(true, k.filter("lowpass", 700), k.gain(.55 * level));
  };
  const SOUNDS = {
    pluie: (k) => rain(k, 1),
    orage: (k) => {
      rain(k, 1.25);
      const thunder = () => k.burst(true, random(1.6, 3), random(.05, .5), random(3, 7), k.filter("lowpass", random(90, 220)));
      k.every(12_000, 40_000, thunder);
    },
    vagues: (k) => {
      for (const [seconds, level] of [[9, .8], [13, .6]]) {
        const swell = k.gain(level / 2), tone = k.filter("lowpass", 900);
        k.hiss(true, k.filter("highpass", 80), tone, swell);
        k.sway(swell.gain, seconds, level / 2.2);
        k.sway(tone.frequency, seconds, 600);
        const foam = k.gain(.05);
        k.hiss(false, k.filter("highpass", 2500), foam);
        k.sway(foam.gain, seconds, .05);
      }
    },
    riviere: (k) => {
      for (const [tone, seconds] of [[500, 1.7], [900, 1.1], [1700, .8]]) {
        const band = k.filter("bandpass", tone, 1.2);
        k.hiss(false, band, k.gain(.4));
        k.sway(band.frequency, seconds, tone * .22);
      }
    },
    vent: (k) => {
      for (const [tone, seconds] of [[320, 11], [620, 7]]) {
        const band = k.filter("bandpass", tone, 2.2), level = k.gain(.8);
        k.hiss(true, band, level);
        k.sway(band.frequency, seconds, tone * .4);
        k.sway(level.gain, seconds * 1.7, .5);
      }
    },
    feu: (k) => {
      const level = k.gain(.7);
      k.hiss(true, k.filter("lowpass", 420), level);
      k.sway(level.gain, 3.1, .15);
      k.every(40, 420, () => k.burst(false, random(.15, .9), .001, random(.01, .06), k.filter("bandpass", random(1200, 5200), 1.5)));
    },
    foret: (k) => {
      const leaves = k.gain(.3);
      k.hiss(false, k.filter("bandpass", 2600, .5), leaves);
      k.sway(leaves.gain, 8, .14);
      k.hiss(true, k.filter("lowpass", 380), k.gain(.3));
      // Chant d'oiseau : quelques notes glissées, chaque fois différentes.
      const bird = () => {
        const voice = context.createOscillator(), shape = k.gain(0), base = random(2300, 4200), notes = Math.round(random(2, 6));
        k.chain(voice, shape, k.out);
        let at = context.currentTime + .02;
        for (let i = 0; i < notes; i++) {
          const length = random(.05, .16), from = base * random(.85, 1.2);
          voice.frequency.setValueAtTime(from, at);
          voice.frequency.exponentialRampToValueAtTime(from * random(.75, 1.4), at + length);
          shape.gain.setValueAtTime(0, at);
          shape.gain.linearRampToValueAtTime(random(.02, .07), at + length * .3);
          shape.gain.linearRampToValueAtTime(0, at + length);
          at += length + random(.03, .14);
        }
        voice.start(); voice.stop(at + .05);
        voice.onended = () => shape.disconnect();
      };
      k.every(900, 5200, bird);
    },
    cafe: (k) => {
      // Brouhaha : plusieurs voix sans paroles, chacune à son rythme.
      for (const [tone, seconds] of [[260, 1.3], [420, .9], [640, 1.7], [980, 1.1]]) {
        const band = k.filter("bandpass", tone, 2.4), level = k.gain(.34);
        k.hiss(true, band, level);
        k.sway(level.gain, seconds, .2);
        k.sway(band.frequency, seconds * 2.3, tone * .2);
      }
      k.hiss(false, k.filter("bandpass", 1500, .6), k.gain(.035));
      // Vaisselle.
      k.every(1800, 9000, () => { for (let i = 0; i < random(1, 3); i++) k.burst(false, random(.1, .45), .001, random(.05, .18), k.filter("bandpass", random(3200, 6800), 18)); });
      // Machine à expresso.
      k.every(25_000, 60_000, () => k.burst(false, .16, 1.2, random(3, 6), k.filter("bandpass", 3400, .8)));
    },
    nuit: (k) => {
      k.hiss(true, k.filter("lowpass", 500), k.gain(.25));
      for (const [tone, from, to] of [[4300, 700, 1300], [4900, 1100, 2600], [3700, 1700, 4200]]) {
        const cricket = context.createOscillator(), shape = k.gain(0);
        cricket.frequency.value = tone;
        k.chain(k.run(cricket), shape, k.out);
        k.every(from, to, () => {
          for (let i = 0; i < 4; i++) {
            const at = context.currentTime + i * .055;
            shape.gain.setValueAtTime(0, at);
            shape.gain.linearRampToValueAtTime(.045, at + .012);
            shape.gain.linearRampToValueAtTime(0, at + .042);
          }
        });
      }
    },
    ventilateur: (k) => {
      const level = k.gain(.9);
      k.hiss(true, k.filter("lowpass", 900), level);
      k.sway(level.gain, .16, .12);
      const hum = context.createOscillator();
      hum.frequency.value = 98;
      k.chain(k.run(hum), k.gain(.05), k.out);
    },
    brun: (k) => k.hiss(true, k.gain(.9)),
    blanc: (k) => k.hiss(false, k.gain(.5)),
  };
  const file = (id) => {
    const k = kit(), audio = new Audio(`/son?${id}`);
    audio.loop = true;
    context.createMediaElementSource(audio).connect(k.out);
    audio.play().catch(() => {});
    const stop = k.stop;
    k.stop = () => { audio.pause(); audio.removeAttribute("src"); audio.load(); stop(); };
    return k;
  };

  let rest;
  window.F.ambiance = ({ volume, sounds, files, fondu }) => {
    if (!context && !Object.keys(sounds).length) return;
    start();
    const now = context.currentTime, slow = fondu ? 4 : .15;
    // L'oreille suit une courbe, pas une droite.
    master.gain.setTargetAtTime((volume / 100) ** 2 * 1.4, now, .1);
    for (const [id, level] of Object.entries(sounds)) {
      let sound = playing.get(id);
      if (!sound) {
        if (files.includes(id)) sound = file(id);
        else if (SOUNDS[id]) SOUNDS[id](sound = kit());
        else continue;
        playing.set(id, sound);
      }
      sound.out.gain.setTargetAtTime((level / 100) ** 2, now, .25);
    }
    for (const [id, sound] of playing) {
      if (sounds[id]) continue;
      playing.delete(id);
      sound.out.gain.setTargetAtTime(0, now, slow);
      setTimeout(sound.stop, slow * 6000);
    }
    clearTimeout(rest);
    // Contexte audio au repos : sinon il réveille le processeur en permanence.
    if (!playing.size) rest = setTimeout(() => context.suspend(), slow * 6000 + 500);
    window.F.sons = playing.size;
  };
  window.F.carillon = () => {
    start();
    [659.3, 784, 1046.5].forEach((tone, n) => {
      const note = context.createOscillator(), shape = context.createGain(), at = context.currentTime + .05 + n * .22;
      note.frequency.value = tone;
      shape.gain.setValueAtTime(0, at);
      shape.gain.linearRampToValueAtTime(.22, at + .015);
      shape.gain.exponentialRampToValueAtTime(.0001, at + 1.4);
      note.connect(shape).connect(context.destination);
      note.start(at);
      note.stop(at + 1.5);
    });
    clearTimeout(rest);
    if (!playing.size) rest = setTimeout(() => context.suspend(), 3000);
  };
})();
