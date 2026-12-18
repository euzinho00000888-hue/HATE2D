// Som do jogo com Web Audio: posição 3D, filtros e efeitos. Também cuida dos vídeos.
function createAudio({url, ended, video}) {
  let ctx, out, master = 1, model = 'inverseclamped';
  const buffers = new Map(), sources = new Map(), effects = new Map(), videos = new Map();
  let listener = [0, 0, 0, 0, 0, -1, 0, 1, 0];

  function start() {
    if (!ctx) {
      ctx = new AudioContext();
      out = ctx.createGain();
      out.gain.value = master;
      out.connect(ctx.destination);
      applyListener();
    }
    if (ctx.state === 'suspended') ctx.resume().catch(() => {});
    return ctx;
  }
  for (const t of ['pointerdown', 'keydown', 'touchend']) addEventListener(t, () => ctx && start());

  const node = (kind, values = {}, ...args) => {
    const n = ctx['create' + kind](...args);
    for (const [k, v] of Object.entries(values)) n[k] instanceof AudioParam ? n[k].value = v : n[k] = v;
    return n;
  };
  const chain = (...list) => list.reduce((a, b) => (a.connect(b), b));
  const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
  const db = v => 20 * Math.log10(clamp(v, .001, 10));

  // filtro do LÖVE: volume geral mais corte de agudos (lowpass), graves (highpass) ou os dois
  function filterNodes(f) {
    const list = [node('Gain', {gain: f.volume})];
    if (f.type !== 'highpass') list.push(node('BiquadFilter', {type: 'highshelf', frequency: 5000, gain: db(f.highgain)}));
    if (f.type !== 'lowpass') list.push(node('BiquadFilter', {type: 'lowshelf', frequency: 250, gain: db(f.lowgain)}));
    chain(...list);
    return {input: list[0], output: list.at(-1), nodes: list};
  }

  function buildEffect(p) {
    const n = (key, fallback) => p[key] === undefined || isNaN(+p[key]) ? fallback : +p[key];
    const input = node('Gain'), output = node('Gain', {gain: n('volume', 1)});
    const oscillators = [];
    const osc = (frequency, type = 'sine') => {
      const o = node('Oscillator', {type, frequency});
      o.start(); oscillators.push(o);
      return o;
    };
    if (p.type === 'reverb') {
      const decay = clamp(n('decaytime', 1.49), .1, 20), pre = clamp(n('reflectionsdelay', .007) + n('latereverbdelay', .011), 0, .4);
      const rate = ctx.sampleRate, size = Math.ceil(rate * (decay + pre)), ir = ctx.createBuffer(2, size, rate);
      const bright = clamp(n('decayhighratio', .83) * n('highgain', .89), .05, 1);
      for (let c = 0; c < 2; c++) {
        const d = ir.getChannelData(c);
        let last = 0;
        for (let i = Math.floor(pre * rate); i < size; i++) {
          const t = i / rate - pre, k = clamp(1 - t / decay * (1 - bright), bright * .3, 1);
          last += (Math.random() * 2 - 1 - last) * k;
          d[i] = last * Math.pow(10, -3 * t / decay);
        }
      }
      chain(input, node('Convolver', {buffer: ir}), node('Gain', {gain: clamp(n('gain', .32), 0, 1)}), output);
    } else if (p.type === 'echo') {
      const delay = node('Delay', {delayTime: clamp(n('delay', .1) + n('tapdelay', .1), .001, 1)}, 2);
      const damp = node('BiquadFilter', {type: 'lowpass', frequency: 20000 * Math.pow(1 - clamp(n('damping', .5), 0, .99), 2) + 500});
      chain(input, delay, damp, node('Gain', {gain: clamp(n('feedback', .5), 0, .95)}), delay);
      chain(damp, output);
    } else if (p.type === 'distortion') {
      const amount = 1 + clamp(n('edge', .2), 0, 1) * 60, curve = new Float32Array(2048);
      for (let i = 0; i < 2048; i++) { const x = i / 1023.5 - 1; curve[i] = Math.tanh(x * amount) / Math.tanh(amount); }
      chain(input, node('BiquadFilter', {type: 'lowpass', frequency: clamp(n('lowcut', 8000), 80, 24000)}),
        node('WaveShaper', {curve, oversample: '4x'}),
        node('BiquadFilter', {type: 'peaking', frequency: clamp(n('center', 3600), 80, 24000), Q: 1, gain: 3}),
        node('Gain', {gain: clamp(n('gain', .5), 0, 1)}), output);
    } else if (p.type === 'chorus' || p.type === 'flanger') {
      const flanger = p.type === 'flanger', base = n('delay', flanger ? .002 : .016);
      const delay = node('Delay', {delayTime: base + .0001}, 1);
      const wave = p.waveform === 'sine' ? 'sine' : 'triangle';
      chain(osc(n('rate', flanger ? .27 : 1.1), wave), node('Gain', {gain: base * clamp(n('depth', flanger ? 1 : .1), 0, 1)}), delay.delayTime);
      chain(input, delay, node('Gain', {gain: clamp(n('feedback', flanger ? -.5 : .25), -.95, .95)}), delay);
      chain(delay, output);
    } else if (p.type === 'ringmodulator') {
      const ring = node('Gain', {gain: 0});
      const wave = {sawtooth: 'sawtooth', square: 'square'}[p.waveform] || 'sine';
      osc(n('frequency', 440), wave).connect(ring.gain);
      chain(input, node('BiquadFilter', {type: 'highpass', frequency: clamp(n('highcut', 800), 10, 24000)}), ring, output);
    } else if (p.type === 'compressor') {
      chain(input, n('enable', 1) ? node('DynamicsCompressor', {threshold: -24, ratio: 12}) : node('Gain'), output);
    } else if (p.type === 'equalizer') {
      chain(input,
        node('BiquadFilter', {type: 'lowshelf', frequency: n('lowcut', 200), gain: db(n('lowgain', 1))}),
        node('BiquadFilter', {type: 'peaking', frequency: n('lowmidfrequency', 500), Q: 1 / clamp(n('lowmidbandwidth', 1), .01, 1), gain: db(n('lowmidgain', 1))}),
        node('BiquadFilter', {type: 'peaking', frequency: n('highmidfrequency', 3000), Q: 1 / clamp(n('highmidbandwidth', 1), .01, 1), gain: db(n('highmidgain', 1))}),
        node('BiquadFilter', {type: 'highshelf', frequency: n('highcut', 6000), gain: db(n('highgain', 1))}), output);
    } else chain(input, output);
    output.connect(out);
    return {input, output, stop() { oscillators.forEach(o => o.stop()); input.disconnect(); output.disconnect(); }};
  }

  function applyListener() {
    if (!ctx) return;
    const l = ctx.listener, [x, y, z, fx, fy, fz, ux, uy, uz] = listener;
    if (l.positionX) {
      [l.positionX, l.positionY, l.positionZ, l.forwardX, l.forwardY, l.forwardZ, l.upX, l.upY, l.upZ]
        .forEach((p, i) => p.value = listener[i]);
    } else { l.setPosition(x, y, z); l.setOrientation(fx, fy, fz, ux, uy, uz); }
  }

  function get(id) {
    let s = sources.get(id);
    if (!s) sources.set(id, s = {id, volume: 1, pitch: 1, loop: false, offset: 0, spatial: null, filter: null, sends: new Map(), player: null, wanted: false});
    return s;
  }
  function load(file) {
    let b = buffers.get(file);
    if (!b) {
      b = fetch(url(file)).then(r => r.ok ? r.arrayBuffer() : Promise.reject(r.status)).then(d => ctx.decodeAudioData(d)).catch(() => null);
      buffers.set(file, b);
    }
    return b;
  }

  // fonte → filtro → volume → posição → saída (e envios para os efeitos)
  function wire(s) {
    const p = s.player;
    if (!p) return;
    for (const n of p.graph) n.disconnect();
    p.node.disconnect();
    p.graph = [p.gain];
    let head = p.node;
    if (s.filter) {
      const f = filterNodes(s.filter);
      head.connect(f.input); head = f.output; p.graph.push(...f.nodes);
    }
    head.connect(p.gain);
    let tail = p.gain;
    const sp = s.spatial;
    if (sp && p.node.buffer.numberOfChannels === 1) {
      const pan = node('Panner', {panningModel: 'equalpower',
        distanceModel: model.startsWith('linear') ? 'linear' : model.startsWith('exponent') ? 'exponential' : 'inverse',
        refDistance: Math.max(0, sp.ref), maxDistance: Math.max(.001, sp.max), rolloffFactor: model === 'none' ? 0 : sp.rolloff});
      // fonte relativa: a posição é medida a partir do ouvinte
      const [x, y, z] = sp.relative ? [0, 1, 2].map(i => sp.pos[i] + listener[i]) : sp.pos;
      if (pan.positionX) { pan.positionX.value = x; pan.positionY.value = y; pan.positionZ.value = z; }
      else pan.setPosition(x, y, z);
      tail.connect(pan); tail = pan; p.graph.push(pan); p.panner = pan;
    } else p.panner = null;
    tail.connect(out);
    for (const [name, filter] of s.sends) {
      const e = effects.get(name);
      if (!e) continue;
      if (filter) {
        const f = filterNodes(filter);
        chain(tail, f.input); f.output.connect(e.input); p.graph.push(...f.nodes);
      } else tail.connect(e.input);
    }
  }
  function halt(s) {
    const p = s.player;
    if (!p) return;
    s.player = null;
    p.node.onended = null;
    try { p.node.stop(); } catch {}
    p.node.disconnect();
    for (const n of p.graph) n.disconnect();
  }
  function elapsed(s) {
    const p = s.player;
    if (!p) return s.offset;
    const t = p.from + (ctx.currentTime - p.at) * p.rate, d = p.node.buffer.duration;
    return s.loop ? t % d : Math.min(t, d);
  }
  async function play(s) {
    s.wanted = true;
    if (s.player || s.loading) return;
    s.loading = true;
    const buffer = await load(s.file);
    s.loading = false;
    if (!s.wanted || s.player || sources.get(s.id) !== s) return;
    if (!buffer) return ended(s.id);
    const from = s.offset < buffer.duration ? s.offset : 0;
    const src = node('BufferSource', {buffer, loop: s.loop, playbackRate: clamp(s.pitch, .05, 16)});
    s.player = {node: src, gain: node('Gain', {gain: s.volume}), graph: [], at: ctx.currentTime, from, rate: s.pitch};
    wire(s);
    src.onended = () => { halt(s); s.offset = 0; s.wanted = false; sources.delete(s.id); ended(s.id); };
    src.start(0, from);
  }

  const decode = t => decodeURIComponent(t);
  function filterFrom(type, volume, high, low) { return type ? {type, volume: +volume, highgain: +high, lowgain: +low} : null; }

  function movie(args) {
    const [id, op, value, file] = args;
    let v = videos.get(id);
    if (op === 'release') { v?.el.pause(); videos.delete(id); return; }
    if (!v) {
      const el = document.createElement('video');
      el.playsInline = true;
      el.volume = clamp(master, 0, 1);
      v = {el, ready: fetch(url(file)).then(r => r.blob()).then(b => {
        el.src = URL.createObjectURL(b.slice(0, b.size, file.toLowerCase().endsWith('.webm') ? 'video/webm' : 'video/mp4'));
      })};
      videos.set(id, v);
      video(+id, el);
    }
    v.ready.then(() => {
      if (op === 'play') { v.el.currentTime = +value; v.el.play().catch(() => { v.el.muted = true; v.el.play().catch(() => {}); }); }
      else if (op === 'pause') v.el.pause();
      else if (op === 'seek') v.el.currentTime = +value;
    });
  }

  // uma linha do cabeçalho X-Audio; devolve false se não for de som
  function command(cmd, args) {
    if (cmd === 'video') return movie(args), true;
    if (cmd === 'master') {
      master = +args[0];
      if (out) out.gain.value = master;
      for (const v of videos.values()) v.el.volume = clamp(master, 0, 1);
      return true;
    }
    if (cmd === 'stopall') { for (const s of sources.values()) { s.wanted = false; halt(s); } sources.clear(); return true; }
    if (!['play', 'set', 'stop', 'pause', 'sk', 'sp', 'sf', 'se', 'fx', 'dm', 'listener', 'beep'].includes(cmd)) return false;
    start();
    if (cmd === 'listener') { listener = args.map(Number); applyListener(); }
    else if (cmd === 'dm') model = args[0];
    else if (cmd === 'fx') {
      const name = decode(args[0]);
      effects.get(name)?.stop();
      effects.delete(name);
      if (args[1]) effects.set(name, buildEffect(Object.fromEntries(args[1].split(';').map(kv => kv.split('=').map(decode)))));
      for (const s of sources.values()) if (s.sends.has(name)) wire(s);
    } else if (cmd === 'beep') {
      const [freq, seconds, wave, volume] = args, end = ctx.currentTime + Math.min(+seconds || .15, 5);
      const o = node('Oscillator', {type: ['sine', 'square', 'triangle', 'sawtooth'].includes(wave) ? wave : 'square', frequency: +freq || 440});
      const g = node('Gain', {gain: Math.min(1, +volume)});
      g.gain.exponentialRampToValueAtTime(.001, end);
      chain(o, g, out);
      o.start(); o.stop(end);
    } else {
      const s = get(args[0]);
      if (cmd === 'sp') {
        const [, x, y, z, relative, ref, max, rolloff] = args;
        s.spatial = {pos: [+x, +y, +z], relative: relative === '1', ref: +ref, max: +max, rolloff: +rolloff};
        wire(s);
      } else if (cmd === 'sf') { s.filter = filterFrom(args[2], args[3], args[4], args[5]); wire(s); }
      else if (cmd === 'se') {
        const name = decode(args[1]);
        if (args[2] === '1') s.sends.set(name, filterFrom(args[3], args[4], args[5], args[6])); else s.sends.delete(name);
        wire(s);
      } else if (cmd === 'sk') {
        s.offset = +args[1];
        if (s.player) { halt(s); play(s); }
      } else if (cmd === 'stop') { s.wanted = false; halt(s); sources.delete(args[0]); }
      else if (cmd === 'pause') { s.offset = s.player ? elapsed(s) : s.offset; s.wanted = false; halt(s); }
      else {
        const [, volume, pitch, loop, ...file] = args;
        if (s.player) { s.player.from = elapsed(s); s.player.at = ctx.currentTime; s.player.rate = +pitch; }
        Object.assign(s, {volume: +volume, pitch: +pitch, loop: loop === '1', file: file.join('\t')});
        if (s.player) {
          s.player.gain.gain.value = s.volume;
          s.player.node.playbackRate.value = clamp(s.pitch, .05, 16);
          s.player.node.loop = s.loop;
        }
        if (cmd === 'play') play(s);
      }
    }
    return true;
  }

  function reset() {
    command('stopall', []);
    for (const e of effects.values()) e.stop();
    effects.clear(); buffers.clear();
    for (const v of videos.values()) v.el.pause();
    videos.clear();
    master = 1; model = 'inverseclamped';
    if (out) out.gain.value = 1;
    listener = [0, 0, 0, 0, 0, -1, 0, 1, 0];
    applyListener();
  }
  return {command, reset};
}
