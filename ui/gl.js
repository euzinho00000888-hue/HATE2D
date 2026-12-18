// Modo GPU: executa com WebGL2 os comandos gravados por src/gpu.rs.
function createGPU(report) {
  const canvas = document.createElement('canvas');
  const gl = canvas.getContext('webgl2', {alpha: false, antialias: false, depth: true, stencil: true, preserveDrawingBuffer: true, premultipliedAlpha: false});
  if (!gl) return null;
  const text = new TextDecoder();
  let textures, targets, meshes, shaders, videos, state, target, current, enabled = [];
  let programs = [], glyphless;

  const batchBuffer = gl.createBuffer(), meshIndex = gl.createBuffer();

  // ---- shaders: o GLSL do LÖVE vira GLSL ES 3.00
  const clean = code => code.replace(/^\s*#(version|pragma).*$/gm, '');
  const HEAD = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
#define extern uniform
#define number float
#define Image sampler2D
#define Texel texture
#define texture2D texture
`;
  const vertexSource = code => HEAD + `#define VERTEX
#define attribute in
#define varying out
in vec4 VertexPosition;
in vec4 VertexTexCoord;
in vec4 VertexColor;
uniform vec4 ConstantColor;
uniform mat4 TransformMatrix;
uniform mat4 ProjectionMatrix;
uniform vec4 love_ScreenSize;
#define TransformProjectionMatrix (ProjectionMatrix * TransformMatrix)
out vec4 VaryingTexCoord;
out vec4 VaryingColor;
#line 1
${clean(code) || 'vec4 position(mat4 m, vec4 v) { return m * v; }'}
void main() {
  VaryingTexCoord = VertexTexCoord;
  VaryingColor = VertexColor * ConstantColor;
  gl_Position = position(ProjectionMatrix * TransformMatrix, VertexPosition);
}`;
  const pixelSource = code => HEAD + `#define PIXEL
#define varying in
in vec4 VaryingTexCoord;
in vec4 VaryingColor;
uniform sampler2D MainTex;
uniform vec4 love_ScreenSize;
uniform vec2 love_Flip;
#define love_PixelCoord vec2(gl_FragCoord.x, love_Flip.x * gl_FragCoord.y + love_Flip.y)
out vec4 love_FragColor;
#line 1
${clean(code) || 'vec4 effect(vec4 c, Image t, vec2 tc, vec2 sc) { return Texel(t, tc) * c; }'}
void main() {
  love_FragColor = effect(VaryingColor, MainTex, VaryingTexCoord.xy, love_PixelCoord);
}`;

  function compile(vertex, pixel) {
    const program = gl.createProgram();
    for (const [type, source, label] of [[gl.VERTEX_SHADER, vertexSource(vertex), 'vértice'], [gl.FRAGMENT_SHADER, pixelSource(pixel), 'pixel']]) {
      const s = gl.createShader(type);
      gl.shaderSource(s, source);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
        report(`shader de ${label}: ${gl.getShaderInfoLog(s).trim()}`);
        return programs[0];
      }
      gl.attachShader(program, s);
      gl.deleteShader(s);
    }
    ['VertexPosition', 'VertexTexCoord', 'VertexColor'].forEach((n, i) => gl.bindAttribLocation(program, i, n));
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      report('shader: ' + gl.getProgramInfoLog(program).trim());
      return programs[0];
    }
    const locations = new Map();
    const p = {program, samplers: new Map(), attributes: new Map(), at(name) {
      if (!locations.has(name)) locations.set(name, gl.getUniformLocation(program, name));
      return locations.get(name);
    }};
    gl.useProgram(program);
    gl.uniform1i(p.at('MainTex'), 0);
    return p;
  }

  function texture(w, h, pixels) {
    const t = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return {tex: t, w, h, linear: null};
  }
  function bind(unit, entry, linear) {
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, entry.tex);
    if (entry.linear !== linear) {
      entry.linear = linear;
      const f = linear ? gl.LINEAR : gl.NEAREST;
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, f);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, f);
    }
  }
  function drop(id) {
    const t = textures.get(id), c = targets.get(id), v = videos.get(id);
    if (t) gl.deleteTexture(t.tex);
    if (c) { gl.deleteFramebuffer(c.fb); gl.deleteRenderbuffer(c.depth); }
    if (v) v.el.pause();
    textures.delete(id); targets.delete(id); videos.delete(id);
  }

  function reset() {
    if (textures) {
      for (const id of [...textures.keys(), ...videos.keys()]) drop(id);
      for (const m of meshes.values()) gl.deleteBuffer(m.buffer);
      for (const s of shaders.values()) if (s !== programs[0]) gl.deleteProgram(s.program);
    }
    textures = new Map(); targets = new Map(); meshes = new Map(); shaders = new Map(); videos = videos || new Map();
    videos.clear();
    state = {blend: 0, scissor: null, mask: 15, depth: 0, write: 0, cull: 0, stencil: [0, 0, 0]};
    target = 0;
    if (!programs[0]) programs[0] = compile('', '');
    current = programs[0];
    textures.set(0, texture(1, 1, new Uint8Array([255, 255, 255, 255])));
  }

  const size = () => target ? targets.get(target) : {w: canvas.width, h: canvas.height};

  function apply() {
    const s = state, {h} = size();
    gl.bindFramebuffer(gl.FRAMEBUFFER, target ? targets.get(target).fb : null);
    const {w: vw, h: vh} = size();
    gl.viewport(0, 0, vw, vh);
    if (s.blend === 3) gl.disable(gl.BLEND);
    else {
      gl.enable(gl.BLEND);
      if (s.blend === 0) gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      else if (s.blend === 1) gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE, gl.ZERO, gl.ONE);
      else gl.blendFuncSeparate(gl.DST_COLOR, gl.ZERO, gl.DST_COLOR, gl.ZERO);
    }
    if (s.scissor) {
      const [x, y, sw, sh] = s.scissor;
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(x, target ? y : h - y - sh, Math.max(0, sw), Math.max(0, sh));
    } else gl.disable(gl.SCISSOR_TEST);
    const writing = s.stencil[0] === 1;
    gl.colorMask(!writing && !!(s.mask & 1), !writing && !!(s.mask & 2), !writing && !!(s.mask & 4), !writing && !!(s.mask & 8));
    if (s.depth) {
      gl.enable(gl.DEPTH_TEST);
      gl.depthFunc([0, gl.LESS, gl.LEQUAL, gl.EQUAL, gl.GEQUAL, gl.GREATER, gl.NOTEQUAL, gl.NEVER, gl.ALWAYS][s.depth]);
    } else gl.disable(gl.DEPTH_TEST);
    gl.depthMask(!!(s.depth && s.write));
    const [mode, cmp, value] = s.stencil;
    if (!mode) gl.disable(gl.STENCIL_TEST);
    else {
      gl.enable(gl.STENCIL_TEST);
      // o LÖVE compara "guardado <op> valor"; o WebGL, "valor <op> guardado"
      gl.stencilFunc(mode === 1 ? gl.ALWAYS : [gl.ALWAYS, gl.EQUAL, gl.NOTEQUAL, gl.LESS, gl.LEQUAL, gl.GREATER, gl.GEQUAL][cmp], value, 255);
      gl.stencilOp(gl.KEEP, gl.KEEP, mode === 1 ? gl.REPLACE : gl.KEEP);
    }
  }

  // programa, matrizes e texturas de um desenho
  function prepare(source, linear, transform, color) {
    const p = current, {w, h} = size(), flip = target ? 1 : -1;
    gl.useProgram(p.program);
    gl.uniformMatrix4fv(p.at('ProjectionMatrix'), true, [2 / w, 0, 0, -1, 0, flip * 2 / h, 0, -flip, 0, 0, 1, 0, 0, 0, 0, 1]);
    const [a, b, c, d, e, f] = transform;
    gl.uniformMatrix4fv(p.at('TransformMatrix'), true, [a, c, 0, e, b, d, 0, f, 0, 0, 1, 0, 0, 0, 0, 1]);
    gl.uniform4f(p.at('ConstantColor'), ...color);
    gl.uniform4f(p.at('love_ScreenSize'), w, h, 0, 0);
    gl.uniform2f(p.at('love_Flip'), target ? 1 : -1, target ? 0 : h);
    let unit = 1;
    for (const [name, id] of p.samplers) {
      const t = textures.get(id);
      if (!t) continue;
      bind(unit, t, t.linear ?? true);
      gl.uniform1i(p.at(name), unit++);
    }
    bind(0, textures.get(source) || videos.get(source) || textures.get(0), linear);
  }
  function attribute(location, n, type, normalized, stride, offset) {
    gl.enableVertexAttribArray(location);
    enabled[location] = true;
    gl.vertexAttribPointer(location, n, type, normalized, stride, offset);
  }
  function clearAttributes() {
    enabled.forEach((on, i) => on && gl.disableVertexAttribArray(i));
    enabled = [];
    gl.vertexAttrib4f(1, 0, 0, 0, 0);
    gl.vertexAttrib4f(2, 1, 1, 1, 1);
  }
  const IDENTITY = [1, 0, 0, 1, 0, 0], WHITE = [1, 1, 1, 1];

  function drawVertices(source, linear, data, count, transform = IDENTITY) {
    apply();
    gl.disable(gl.CULL_FACE);
    prepare(source, linear, transform, WHITE);
    clearAttributes();
    gl.bindBuffer(gl.ARRAY_BUFFER, batchBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STREAM_DRAW);
    attribute(0, 2, gl.FLOAT, false, 20, 0);
    attribute(1, 2, gl.FLOAT, false, 20, 8);
    attribute(2, 4, gl.UNSIGNED_BYTE, true, 20, 16);
    gl.drawArrays(gl.TRIANGLES, 0, count);
  }

  function run(buffer) {
    const view = new DataView(buffer);
    let at = 0;
    const u8 = () => view.getUint8(at++);
    const u32 = () => (at += 4, view.getUint32(at - 4, true));
    const i32 = () => (at += 4, view.getInt32(at - 4, true));
    const f32 = () => (at += 4, view.getFloat32(at - 4, true));
    const bytes = n => (at += n, new Uint8Array(buffer, at - n, n));
    const str = () => text.decode(bytes(u32()));
    const floats = n => (at += n * 4, new Float32Array(buffer.slice(at - n * 4, at)));
    const six = () => [f32(), f32(), f32(), f32(), f32(), f32()];
    const rgba = () => [...bytes(4)].map(v => v / 255);

    while (at < buffer.byteLength) {
      const op = u8();
      if (op === 1) {
        const w = u32(), h = u32();
        if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
      } else if (op === 2) {
        const id = u32(), w = u32(), h = u32();
        drop(id);
        gl.activeTexture(gl.TEXTURE0);
        textures.set(id, texture(w, h, bytes(w * h * 4)));
      } else if (op === 3) {
        const id = u32(), w = u32(), h = u32();
        drop(id);
        gl.activeTexture(gl.TEXTURE0);
        const t = texture(w, h, null), fb = gl.createFramebuffer(), depth = gl.createRenderbuffer();
        gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t.tex, 0);
        gl.bindRenderbuffer(gl.RENDERBUFFER, depth);
        gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH24_STENCIL8, w, h);
        gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_STENCIL_ATTACHMENT, gl.RENDERBUFFER, depth);
        textures.set(id, t);
        targets.set(id, {fb, depth, w, h});
      } else if (op === 4) drop(u32());
      else if (op === 5) {
        const id = u32();
        target = targets.has(id) ? id : 0;
        if (target) {
          gl.bindFramebuffer(gl.FRAMEBUFFER, targets.get(target).fb);
          gl.disable(gl.SCISSOR_TEST);
          gl.depthMask(true);
          gl.clear(gl.DEPTH_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
        }
      } else if (op === 6) {
        const [r, g, b, a] = rgba();
        apply();
        gl.colorMask(true, true, true, true);
        gl.depthMask(true);
        gl.clearColor(r, g, b, a);
        gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
      } else if (op === 7) {
        const id = u32(), linear = !!u8(), count = u32();
        drawVertices(id, linear, bytes(count * 20), count);
      } else if (op === 8) {
        const blend = u8(), on = u8(), rect = [i32(), i32(), i32(), i32()];
        const mask = u8(), depth = u8(), write = u8(), cull = u8(), stencil = [u8(), u8(), u8()];
        state = {blend, scissor: on ? rect : null, mask, depth, write, cull, stencil};
      } else if (op === 9) {
        const id = u32(), vertex = str(), pixel = str();
        shaders.set(id, compile(vertex, pixel));
      } else if (op === 10) current = shaders.get(u32()) || programs[0];
      else if (op === 11) {
        const p = shaders.get(u32()), name = str(), kind = u8(), n = u8(), data = floats(u32());
        if (!p) continue;
        gl.useProgram(p.program);
        const loc = p.at(name);
        if (!loc) continue;
        if (kind === 3) gl['uniformMatrix' + n + 'fv'](loc, true, data);
        else if (kind === 2) gl['uniform' + n + 'iv'](loc, Int32Array.from(data));
        else gl['uniform' + n + 'fv'](loc, data);
      } else if (op === 12) {
        const p = shaders.get(u32()), name = str(), id = u32();
        p?.samplers.set(name, id);
      } else if (op === 13) {
        const id = u32(), layout = str(), data = floats(u32());
        const m = meshes.get(id) || {buffer: gl.createBuffer()};
        gl.bindBuffer(gl.ARRAY_BUFFER, m.buffer);
        gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
        let offset = 0;
        m.attributes = layout.split(';').map(a => {
          const [name, n] = a.split(':');
          const entry = {name, n: +n, offset};
          offset += n * 4;
          return entry;
        });
        m.stride = offset;
        meshes.set(id, m);
      } else if (op === 14) {
        const id = u32(), source = u32(), linear = !!u8(), transform = six(), color = rgba(), count = u32();
        const indices = new Uint32Array(buffer.slice(at, at += count * 4));
        const m = meshes.get(id);
        if (!m) continue;
        apply();
        if (state.cull) {
          gl.enable(gl.CULL_FACE);
          gl.cullFace(state.cull === 1 ? gl.BACK : gl.FRONT);
          gl.frontFace(target ? gl.CW : gl.CCW);
        } else gl.disable(gl.CULL_FACE);
        prepare(source, linear, transform, color);
        clearAttributes();
        gl.bindBuffer(gl.ARRAY_BUFFER, m.buffer);
        for (const a of m.attributes) {
          if (!current.attributes.has(a.name)) current.attributes.set(a.name, gl.getAttribLocation(current.program, a.name));
          const loc = current.attributes.get(a.name);
          if (loc >= 0) attribute(loc, a.n, gl.FLOAT, false, m.stride, a.offset);
        }
        gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, meshIndex);
        gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STREAM_DRAW);
        gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, 0);
      } else if (op === 15) {
        apply();
        gl.stencilMask(255);
        gl.clear(gl.STENCIL_BUFFER_BIT);
      } else if (op === 16) {
        const id = u32(), transform = six(), color = rgba();
        const v = videos.get(id), el = v?.el;
        if (!el || el.readyState < 2) continue;
        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, v.tex);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, el);
        const w = el.videoWidth, h = el.videoHeight, data = new ArrayBuffer(6 * 20), dv = new DataView(data);
        [[0, 0], [w, 0], [w, h], [0, 0], [w, h], [0, h]].forEach(([x, y], i) => {
          [x, y, x / w, y / h].forEach((f, k) => dv.setFloat32(i * 20 + k * 4, f, true));
          color.forEach((c, k) => dv.setUint8(i * 20 + 16 + k, c * 255));
        });
        drawVertices(id, true, data, 6, transform);
      } else if (op === 17) {
        const id = u32();
        if (meshes.has(id)) gl.deleteBuffer(meshes.get(id).buffer);
        meshes.delete(id);
      } else throw new Error('comando de desenho desconhecido: ' + op);
    }
  }

  function video(id, el) {
    gl.activeTexture(gl.TEXTURE0);
    const t = texture(1, 1, new Uint8Array(4));
    videos.set(id, {el, tex: t.tex, linear: null});
  }

  reset();
  return {canvas, run, reset, video};
}
