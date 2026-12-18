-- Som gerado, janela, mouse, sistema, sensores, dados e eventos.
local H = {}
for _, n in ipairs{"audio","write","read","quit","inflate","deflate","sysinfo","paths","th_sleep","os"} do
  H[n] = _G["__h_" .. n]
end
local hostDraw = __h_draw
for name in pairs(_G) do if name:match("^__h_") then _G[name] = nil end end

local function class() local c = {}; c.__index = c; return c end
local function escape(s) return (tostring(s):gsub("[%%\t\n\r]", function(c) return string.format("%%%02X", c:byte()) end)) end
local function command(...) H.audio(table.concat({...}, "\t")) end

-- ---------------------------------------------------------------- love.sound
hate.sound = {}
local SoundData = class()
local MAX_BYTES = 7900000
function hate.sound.newSoundData(a, rate, bits, channels)
  local s
  if type(a) == "string" then
    local data = H.read(a)
    if not data then error("newSoundData: arquivo não encontrado: " .. a, 2) end
    if data:sub(1, 4) ~= "RIFF" or data:sub(9, 12) ~= "WAVE" then error("newSoundData: só arquivos WAV", 2) end
    local pos, fmt, body = 13, nil, nil
    while pos + 7 <= #data do
      local id, size = data:sub(pos, pos + 3), string.unpack("<I4", data, pos + 4)
      if id == "fmt " then fmt = {string.unpack("<I2I2I4I4I2I2", data, pos + 8)}
      elseif id == "data" then body = data:sub(pos + 8, pos + 7 + size) end
      pos = pos + 8 + size + (size & 1)
    end
    if not fmt or not body or fmt[1] ~= 1 or (fmt[6] ~= 8 and fmt[6] ~= 16) then
      error("newSoundData: só WAV PCM de 8 ou 16 bits", 2)
    end
    if #body > MAX_BYTES then error("newSoundData: som grande demais", 2) end
    s = setmetatable({channels = fmt[2], rate = fmt[3], bits = fmt[6], values = {}}, SoundData)
    local step = fmt[6] // 8
    for i = 1, #body - step + 1, step do
      local v
      if step == 1 then v = (body:byte(i) - 128) / 127 else v = string.unpack("<i2", body, i) / 32767 end
      s.values[#s.values+1] = v
    end
    s.count = #s.values // s.channels
  else
    s = setmetatable({count = math.floor(a), rate = rate or 44100, bits = bits or 16,
      channels = channels or 2, values = {}}, SoundData)
    if s.bits ~= 8 and s.bits ~= 16 then error("newSoundData: use 8 ou 16 bits", 2) end
    if s.count < 1 or s.count * s.channels * (s.bits // 8) > MAX_BYTES then
      error("newSoundData: quantidade de amostras inválida", 2)
    end
    for i = 1, s.count * s.channels do s.values[i] = 0 end
  end
  return s
end
local function index(s, i, channel)
  local n = math.floor(i) * (channel and s.channels or 1) + (channel and channel - 1 or 0)
  if n < 0 or n >= s.count * s.channels then error("amostra fora do som", 3) end
  return n + 1
end
function SoundData:getSample(i, channel) return self.values[index(self, i, channel)] end
function SoundData:setSample(i, a, b)
  local channel, v = nil, a
  if b then channel, v = a, b end
  self.values[index(self, i, channel)] = math.max(-1, math.min(1, v))
  self.file = nil
end
function SoundData:getSampleCount() return self.count end
function SoundData:getSampleRate() return self.rate end
function SoundData:getBitDepth() return self.bits end
function SoundData:getChannelCount() return self.channels end
function SoundData:getDuration() return self.count / self.rate end
function SoundData:type() return "SoundData" end
local function wav(s)
  local out, step = {}, s.bits // 8
  for i = 1, s.count * s.channels do
    local v = s.values[i]
    out[i] = step == 1 and string.char(math.floor(v * 127 + 128.5)) or string.pack("<i2", math.floor(v * 32767 + 0.5))
  end
  local body = table.concat(out)
  return "RIFF" .. string.pack("<I4", 36 + #body) .. "WAVEfmt " ..
    string.pack("<I4I2I2I4I4I2I2", 16, 1, s.channels, s.rate, s.rate * s.channels * step, s.channels * step, s.bits) ..
    "data" .. string.pack("<I4", #body) .. body
end
-- arquivo WAV temporário para o som poder ser tocado
local serial = 0
for _, name in ipairs(hate.filesystem.getDirectoryItems("_som")) do hate.filesystem.remove("_som/" .. name) end
local function wavfile(a)
  if not a.file then
    serial += 1
    local name = string.format("_som/%d_%d.wav", os.time(), serial)
    if not H.write(name, wav(a)) then error("newSource: não foi possível gravar o som", 3) end
    a.file = name
  end
  return a.file
end
__audiohost = {audio = H.audio, wavfile = wavfile, draw = hostDraw}

-- ---------------------------------------------------------------- janela
local w = hate.window
local screen = {w = 0, h = 0}
local fullscreen, focused, visible, vsync = false, true, true, 1
function w.setFullscreen(v) command("fullscreen", v and 1 or 0); fullscreen = v and true or false; return true end
function w.getFullscreen() return fullscreen, "desktop" end
function w.getDesktopDimensions()
  if screen.w > 0 then return screen.w, screen.h end
  return w.getMode()
end
function w.isOpen() return true end
function w.close() H.quit() end
function w.hasFocus() return focused end
function w.isVisible() return visible end
function w.setVSync(v) vsync = v end
function w.getVSync() return vsync end
function w.getDPIScale() return 1 end
function w.getNativeDPIScale() return 1 end
function w.toPixels(x, y) return x, y end
function w.fromPixels(x, y) return x, y end
-- a janela mostra o aviso, mas o jogo não espera a resposta
function w.showMessageBox(title, message, a)
  command("msgbox", escape(title), escape(message))
  if type(a) == "table" then return a.enterbutton or 1 end
  return true
end

-- ---------------------------------------------------------------- mouse
local m = hate.mouse
local shown, cursor = true, nil
local Cursor = class()
local css = {arrow = "default", ibeam = "text", wait = "wait", waitarrow = "progress", crosshair = "crosshair",
  sizenwse = "nwse-resize", sizenesw = "nesw-resize", sizewe = "ew-resize", sizens = "ns-resize",
  sizeall = "move", no = "not-allowed", hand = "pointer"}
local function refresh() command("cursor", not shown and "none" or cursor and css[cursor.name] or "default") end
function m.setVisible(v) shown = v and true or false; refresh() end
function m.isVisible() return shown end
function m.getSystemCursor(name)
  if not css[name] then error("cursor desconhecido: " .. tostring(name), 2) end
  return setmetatable({name = name}, Cursor)
end
function Cursor:getType() return self.name end
function m.setCursor(c) cursor = c; refresh() end
function m.getCursor() return cursor end
function m.isCursorSupported() return H.os() ~= "Android" end

local relative = false
function m.setRelativeMode(v)
  v = v and true or false
  if v ~= relative then relative = v; command("relative", v and 1 or 0) end
  return true
end
function m.getRelativeMode() return relative end

-- ---------------------------------------------------------------- teclado
local k = hate.keyboard
local textinput = true
function k.setTextInput(v) textinput = v and true or false end
function k.hasTextInput() return textinput end
local typed = __textinput
function __textinput(t) if textinput then typed(t) end end

-- ---------------------------------------------------------------- sistema
local s = hate.system
local clipboard = ""
function s.getProcessorCount() return (H.sysinfo()) end
function s.getMemorySize() local _, mb = H.sysinfo(); return mb end
function s.setClipboardText(t) clipboard = tostring(t); command("clip", escape(clipboard)) end
-- devolve o que o jogo copiou ou o último texto colado na janela
function s.getClipboardText() return clipboard end
function s.openURL(url)
  url = tostring(url)
  if not (url:match("^https?://") or url:match("^mailto:")) then return false end
  command("openurl", escape(url))
  return true
end

-- ---------------------------------------------------------------- sensores
hate.sensor = {}
local sensors = {accelerometer = {0, 0, 0}, gyroscope = {0, 0, 0}}
local enabled, seen = {}, {}
local function sensor(name) return sensors[name] or error("sensor desconhecido: " .. tostring(name), 3) end
function hate.sensor.hasSensor(name) sensor(name); return seen[name] == true or H.os() == "Android" end
function hate.sensor.isEnabled(name) sensor(name); return enabled[name] == true end
function hate.sensor.setEnabled(name, v)
  sensor(name)
  enabled[name] = v and true or nil
  command("sensor", next(enabled) and 1 or 0)
end
function hate.sensor.getData(name) return table.unpack(sensor(name)) end
function hate.sensor.getName(name) sensor(name); return name end

-- eventos que chegam da janela
function __sys(kind, a, b, c, d)
  if kind == "se" and enabled[a] then
    local v = sensors[a]
    v[1], v[2], v[3], seen[a] = b, c, d, true
    if hate.sensorupdated then hate.sensorupdated(a, b, c, d) end
  elseif kind == "mr" then
    local x, y = hate.mouse.getPosition()
    if hate.mousemoved then hate.mousemoved(x, y, a, b, false) end
  elseif kind == "fo" then
    focused = a == 1
    if hate.focus then hate.focus(focused) end
  elseif kind == "vi" then
    visible = a == 1
    if hate.visible then hate.visible(visible) end
  elseif kind == "sc" then
    screen.w, screen.h, fullscreen = a, b, c == 1
  elseif kind == "cb" then
    clipboard = (a:gsub("%%(%x%x)", function(h) return string.char(tonumber(h, 16)) end))
  end
end

-- ---------------------------------------------------------------- timer, eventos, arquivos
function hate.timer.sleep(seconds) H.th_sleep(seconds) end
function hate.event.restart() H.quit(1) end
local quit = hate.event.quit
function hate.event.quit(a)
  if a ~= "restart" then return quit(a) end
  H.quit(1)
end
function hate.event.wait()
  local e = hate.event.poll()
  return e()
end
local f = hate.filesystem
local identity = "hate2d"
function f.setIdentity(name) identity = tostring(name) end
function f.getIdentity() return identity end
function f.getSaveDirectory() local _, save = H.paths(); return save end
function f.getSource() return (H.paths()) end
function f.getSourceBaseDirectory() return (H.paths():gsub("[/\\][^/\\]*$", "")) end
function f.getRealDirectory(name)
  local project, save = H.paths()
  local where = H.paths(name)
  if where == 1 then return save elseif where == 2 then return project end
end

-- ---------------------------------------------------------------- love.data
local d = hate.data
local ByteData = class()
function d.newByteData(a, offset, size)
  if type(a) == "number" then return setmetatable({s = string.rep("\0", a)}, ByteData) end
  a = type(a) == "table" and a.s or a
  if offset then a = a:sub(offset + 1, offset + (size or #a)) end
  return setmetatable({s = a}, ByteData)
end
d.newDataView = d.newByteData
function ByteData:getString() return self.s end
function ByteData:getSize() return #self.s end
function ByteData:clone() return d.newByteData(self.s) end
function ByteData:type() return "ByteData" end
local function raw(x) return type(x) == "table" and x.s or x end
function d.compress(_, format, data, level)
  local out = H.deflate(format, raw(data))
  if not out then error("love.data.compress: formato não suportado (use zlib, deflate ou gzip)", 2) end
  return out
end
local decompress = d.decompress
function d.decompress(a, format, data) return decompress(a, format, raw(data)) end

local function rol(x, n) return ((x << n) | (x >> (32 - n))) & 0xffffffff end
local function ror(x, n) return rol(x, 32 - n) end
local function pad(s, block, lenbytes, little)
  local bits = #s * 8
  local zeros = (block - lenbytes - 1 - #s) % block
  local len = little and string.pack("<I8", bits) or string.rep("\0", lenbytes - 8) .. string.pack(">I8", bits)
  return s .. "\128" .. string.rep("\0", zeros) .. len
end
local hashes = {}
function hashes.md5(s)
  local shift = {7,12,17,22, 5,9,14,20, 4,11,16,23, 6,10,15,21}
  local K = {}
  for i = 0, 63 do K[i] = math.floor(math.abs(math.sin(i + 1)) * 4294967296) end
  local h = {0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476}
  s = pad(s, 64, 8, true)
  for p = 1, #s, 64 do
    local w = {string.unpack("<" .. string.rep("I4", 16), s, p)}
    local a, b, c, e = h[1], h[2], h[3], h[4]
    for i = 0, 63 do
      local fn, g
      if i < 16 then fn, g = (b & c) | (~b & e), i
      elseif i < 32 then fn, g = (e & b) | (~e & c), (5 * i + 1) % 16
      elseif i < 48 then fn, g = b ~ c ~ e, (3 * i + 5) % 16
      else fn, g = c ~ (b | (~e & 0xffffffff)), (7 * i) % 16 end
      fn = (fn + a + K[i] + w[g + 1]) & 0xffffffff
      a, e, c = e, c, b
      b = (b + rol(fn, shift[(i // 16) * 4 + i % 4 + 1])) & 0xffffffff
    end
    h = {(h[1] + a) & 0xffffffff, (h[2] + b) & 0xffffffff, (h[3] + c) & 0xffffffff, (h[4] + e) & 0xffffffff}
  end
  return string.pack("<I4I4I4I4", table.unpack(h))
end
function hashes.sha1(s)
  local h = {0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0}
  s = pad(s, 64, 8)
  for p = 1, #s, 64 do
    local w = {string.unpack(">" .. string.rep("I4", 16), s, p)}
    for i = 17, 80 do w[i] = rol(w[i-3] ~ w[i-8] ~ w[i-14] ~ w[i-16], 1) end
    local a, b, c, e, f2 = table.unpack(h, 1, 5)
    for i = 1, 80 do
      local fn, k
      if i <= 20 then fn, k = (b & c) | (~b & e), 0x5A827999
      elseif i <= 40 then fn, k = b ~ c ~ e, 0x6ED9EBA1
      elseif i <= 60 then fn, k = (b & c) | (b & e) | (c & e), 0x8F1BBCDC
      else fn, k = b ~ c ~ e, 0xCA62C1D6 end
      local t = (rol(a, 5) + (fn & 0xffffffff) + f2 + k + w[i]) & 0xffffffff
      f2, e, c, b, a = e, c, rol(b, 30), a, t
    end
    for i, v in ipairs{a, b, c, e, f2} do h[i] = (h[i] + v) & 0xffffffff end
  end
  return string.pack(">I4I4I4I4I4", table.unpack(h))
end
local K256 = {0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2}
local K512 = {0x428a2f98d728ae22,0x7137449123ef65cd,0xb5c0fbcfec4d3b2f,0xe9b5dba58189dbbc,0x3956c25bf348b538,0x59f111f1b605d019,0x923f82a4af194f9b,0xab1c5ed5da6d8118,0xd807aa98a3030242,0x12835b0145706fbe,0x243185be4ee4b28c,0x550c7dc3d5ffb4e2,0x72be5d74f27b896f,0x80deb1fe3b1696b1,0x9bdc06a725c71235,0xc19bf174cf692694,0xe49b69c19ef14ad2,0xefbe4786384f25e3,0x0fc19dc68b8cd5b5,0x240ca1cc77ac9c65,0x2de92c6f592b0275,0x4a7484aa6ea6e483,0x5cb0a9dcbd41fbd4,0x76f988da831153b5,0x983e5152ee66dfab,0xa831c66d2db43210,0xb00327c898fb213f,0xbf597fc7beef0ee4,0xc6e00bf33da88fc2,0xd5a79147930aa725,0x06ca6351e003826f,0x142929670a0e6e70,0x27b70a8546d22ffc,0x2e1b21385c26c926,0x4d2c6dfc5ac42aed,0x53380d139d95b3df,0x650a73548baf63de,0x766a0abb3c77b2a8,0x81c2c92e47edaee6,0x92722c851482353b,0xa2bfe8a14cf10364,0xa81a664bbc423001,0xc24b8b70d0f89791,0xc76c51a30654be30,0xd192e819d6ef5218,0xd69906245565a910,0xf40e35855771202a,0x106aa07032bbd1b8,0x19a4c116b8d2d0c8,0x1e376c085141ab53,0x2748774cdf8eeb99,0x34b0bcb5e19b48a8,0x391c0cb3c5c95a63,0x4ed8aa4ae3418acb,0x5b9cca4f7763e373,0x682e6ff3d6b2b8a3,0x748f82ee5defb2fc,0x78a5636f43172f60,0x84c87814a1f0ab72,0x8cc702081a6439ec,0x90befffa23631e28,0xa4506cebde82bde9,0xbef9a3f7b2c67915,0xc67178f2e372532b,0xca273eceea26619c,0xd186b8c721c0c207,0xeada7dd6cde0eb1e,0xf57d4f7fee6ed178,0x06f067aa72176fba,0x0a637dc5a2c898a6,0x113f9804bef90dae,0x1b710b35131c471b,0x28db77f523047d84,0x32caab7b40c72493,0x3c9ebe0a15c9bebc,0x431d67c49c100d4c,0x4cc5d4becb3e42b6,0x597f299cfc657e2a,0x5fcb6fab3ad6faec,0x6c44198c4a475817}
local H256 = {0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19}
local H512 = {0x6a09e667f3bcc908,0xbb67ae8584caa73b,0x3c6ef372fe94f82b,0xa54ff53a5f1d36f1,0x510e527fade682d1,0x9b05688c2b3e6c1f,0x1f83d9abfb41bd6b,0x5be0cd19137e2179}
local H384 = {0xcbbb9d5dc1059ed8,0x629a292a367cd507,0x9159015a3070dd17,0x152fecd8f70e5939,0x67332667ffc00b31,0x8eb44a8768581511,0xdb0c2e0d64f98fa7,0x47b5481dbefa4fa4}
local H224 = {0xc1059ed8,0x367cd507,0x3070dd17,0xf70e5939,0xffc00b31,0x68581511,0x64f98fa7,0xbefa4fa4}
local function sha32(s, init, words)
  local h = {table.unpack(init)}
  s = pad(s, 64, 8)
  for p = 1, #s, 64 do
    local w = {string.unpack(">" .. string.rep("I4", 16), s, p)}
    for i = 17, 64 do
      local x, y = w[i-15], w[i-2]
      w[i] = (w[i-16] + (ror(x, 7) ~ ror(x, 18) ~ (x >> 3)) + w[i-7] + (ror(y, 17) ~ ror(y, 19) ~ (y >> 10))) & 0xffffffff
    end
    local a, b, c, e, f2, g, i2, j = table.unpack(h, 1, 8)
    for i = 1, 64 do
      local t1 = (j + (ror(f2, 6) ~ ror(f2, 11) ~ ror(f2, 25)) + ((f2 & g) ~ (~f2 & i2)) + K256[i] + w[i]) & 0xffffffff
      local t2 = (ror(a, 2) ~ ror(a, 13) ~ ror(a, 22)) + ((a & b) ~ (a & c) ~ (b & c))
      j, i2, g, f2, e, c, b, a = i2, g, f2, (e + t1) & 0xffffffff, c, b, a, (t1 + t2) & 0xffffffff
    end
    for i, v in ipairs{a, b, c, e, f2, g, i2, j} do h[i] = (h[i] + v) & 0xffffffff end
  end
  return string.pack(">" .. string.rep("I4", words), table.unpack(h, 1, words))
end
local function sha64(s, init, words)
  local function r(x, n) return (x >> n) | (x << (64 - n)) end
  local h = {table.unpack(init)}
  s = pad(s, 128, 16)
  for p = 1, #s, 128 do
    local w = {string.unpack(">" .. string.rep("i8", 16), s, p)}
    for i = 17, 80 do
      local x, y = w[i-15], w[i-2]
      w[i] = w[i-16] + (r(x, 1) ~ r(x, 8) ~ (x >> 7)) + w[i-7] + (r(y, 19) ~ r(y, 61) ~ (y >> 6))
    end
    local a, b, c, e, f2, g, i2, j = table.unpack(h, 1, 8)
    for i = 1, 80 do
      local t1 = j + (r(f2, 14) ~ r(f2, 18) ~ r(f2, 41)) + ((f2 & g) ~ (~f2 & i2)) + K512[i] + w[i]
      local t2 = (r(a, 28) ~ r(a, 34) ~ r(a, 39)) + ((a & b) ~ (a & c) ~ (b & c))
      j, i2, g, f2, e, c, b, a = i2, g, f2, e + t1, c, b, a, t1 + t2
    end
    for i, v in ipairs{a, b, c, e, f2, g, i2, j} do h[i] = h[i] + v end
  end
  return string.pack(">" .. string.rep("i8", words), table.unpack(h, 1, words))
end
function hashes.sha224(s) return sha32(s, H224, 7) end
function hashes.sha256(s) return sha32(s, H256, 8) end
function hashes.sha384(s) return sha64(s, H384, 6) end
function hashes.sha512(s) return sha64(s, H512, 8) end
-- aceita hash(funcao, dados) do LÖVE 11 e hash(container, funcao, dados) do 12
function d.hash(a, b, c)
  local name, data = a, b
  if c then name, data = b, c end
  local fn = hashes[name] or error("love.data.hash: função desconhecida: " .. tostring(name), 2)
  return fn(raw(data))
end

-- ---------------------------------------------------------------- funções menores
do
  local g, w, m = hate.graphics, hate.window, hate.mouse
  local fs = hate.filesystem
  local lineStyle, lineJoin, defaultMip, winding = "smooth", "miter", {"linear", 1}, "ccw"
  local maximized, minimized, vsync, position = false, false, 1, {0, 0}
  function g.setLineStyle(s) lineStyle = s end
  function g.getLineStyle() return lineStyle end
  function g.setLineJoin(s) lineJoin = s end
  function g.getLineJoin() return lineJoin end
  function g.setDefaultMipmapFilter(a, b) defaultMip = {a, b or 1} end
  function g.getDefaultMipmapFilter() return defaultMip[1], defaultMip[2] end
  function g.setFrontFaceWinding(s) winding = s end
  function g.getFrontFaceWinding() return winding end
  function g.getPixelWidth() return (g.getDimensions()) end
  function g.getPixelHeight() return select(2, g.getDimensions()) end
  function g.getPixelDimensions() return g.getDimensions() end
  function g.getDPIScale() return 1 end
  function g.isActive() return focused end
  function g.isCreated() return true end
  function g.isGammaCorrect() return false end
  function g.isLowPowerPreferred() return false end
  function g.getRendererInfo() return "WebGL2", "HATE2D", "WebGL", "HATE2D" end
  function g.getSystemLimits() return {pointsize = 64, texturesize = 4096, multicanvas = 8, canvasmsaa = 0, anisotropy = 16, texturelayers = 256, volumetexturesize = 256, cubetexturesize = 4096, renderbuffersamples = 0} end
  function g.getStats() return {drawcalls = 0, canvasswitches = 0, texturememory = 0, images = 0, canvases = 0, fonts = 0, shaderswitches = 0, drawcallsbatched = 0} end
  function g.getSupported() return {canvas = true, npot = true, glsl3 = true, instancing = false, clampzero = true, pixelshaderhighp = true, multicanvasformats = true} end
  function g.getTextureTypes() return {["2d"] = true, array = false, cube = false, volume = false} end
  function g.getCanvasFormats() return {rgba8 = true, depth24 = true, depth24stencil8 = true, normal = true, srgb = false} end
  function g.getImageFormats() return {rgba8 = true, normal = true, srgb = false} end
  function g.discard() end
  function g.flushBatch() end
  function g.resetProjection() end
  function g.newTexture(...) return g.newCanvas(...) end

  function w.getVSync() return vsync end
  function w.setVSync(v) vsync = v end
  function w.getPosition() return position[1], position[2], 1 end
  function w.setPosition(x, y) position = {x, y} end
  function w.getDisplayCount() return 1 end
  function w.getDisplayName() return "Tela" end
  function w.getFullscreenModes() local a, b = w.getDesktopDimensions(); return {{width = a, height = b}} end
  function w.getSafeArea() return 0, 0, g.getDimensions() end
  function w.getSystemTheme() return "dark" end
  function w.hasMouseFocus() return focused end
  function w.isMaximized() return maximized end
  function w.isMinimized() return minimized end
  function w.isOccluded() return not visible end
  function w.isHighDPIAllowed() return false end
  function w.maximize() maximized = true end
  function w.minimize() minimized = true end
  function w.restore() maximized, minimized = false, false end
  function w.focus() end
  function w.requestAttention() end
  function w.setIcon() return true end
  function w.getIcon() return nil end
  function w.isDisplaySleepEnabled() return false end
  function w.setDisplaySleepEnabled() end

  local grabbed = false
  function m.setGrabbed(v) grabbed = v and true or false end
  function m.isGrabbed() return grabbed end
  function m.setPosition() end
  function m.setX() end
  function m.setY() end
  function m.newCursor() return {type = function() return "Cursor" end} end
  function hate.keyboard.isModifierActive() return false end
  function hate.keyboard.isScreenKeyboardVisible() return false end
  function hate.event.pump() end

  local identity = "hate2d"
  function fs.setIdentity(n) identity = n end
  function fs.getIdentity() return identity end
  function fs.isFused() return false end
  function fs.setFused() end
  function fs.getWorkingDirectory() return "." end
  function fs.getUserDirectory() return "." end
  function fs.getAppdataDirectory() return "save" end
  function fs.areSymlinksEnabled() return false end
  function fs.setSymlinksEnabled() end
  function fs.getExecutablePath() return "hate2d" end
  function fs.setSource() end
  function fs.mount() return true end
  function fs.unmount() return false end
  function fs.getCRequirePath() return "" end
  function fs.setCRequirePath() end

  local power = hate.system
  function power.getPowerInfo() return "unknown" end
  function power.getPreferredLocales() return {"pt_BR"} end
  function power.hasBackgroundMusic() return false end
  function hate.touch.getPressure() return 1 end
  function hate.touch.getDeviceType() return "touchscreen" end
  function hate.touch.isMouse() return false end
  function hate.joystick.hasBackgroundEvents() return false end
  function hate.joystick.setBackgroundEvents() end
  function hate.audio.getMeter() return 0 end
  function hate.audio.setMeter() end
  function hate.audio.getPlaybackDevice() return "padrão" end
  function hate.audio.getPlaybackDevices() return {"padrão"} end
  function hate.audio.setPlaybackDevice() return true end
  function hate.audio.getOutputSpatialization() return false end
  function hate.audio.setOutputSpatialization() end
end
