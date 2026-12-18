-- love.audio (3D, filtros e efeitos) e love.video. O som é tocado pela IDE (ui/audio.js);
-- aqui fica o estado, e a posição de reprodução é calculada pelo relógio do jogo.
local H = __audiohost
__audiohost = nil

local au = hate.audio
local function escape(s) return (tostring(s):gsub("[%%\t\n\r;=]", function(c) return string.format("%%%02X", c:byte()) end)) end
local function command(...) H.audio(table.concat({...}, "\t")) end
local function now() return hate.timer.getTime() end
local function copy(t) if type(t) ~= "table" then return t end local c = {} for k, v in pairs(t) do c[k] = copy(v) end return c end

local nextId = 0
local sources = {}      -- tocando
local effects = {}      -- definidos com setEffect
local master = 1
local distanceModel, dopplerScale = "inverseclamped", 1
local listener = {0, 0, 0}
local orientation = {0, 0, -1, 0, 1, 0}
local velocity = {0, 0, 0}

-- duração de um WAV pelo cabeçalho; outros formatos ficam desconhecidos (-1)
local function wavInfo(name)
  local data = hate.filesystem.read(name)
  if not data or data:sub(1, 4) ~= "RIFF" then return -1, 44100, 2 end
  local pos, rate, channels, bytes, size = 13, 44100, 2, 0, 0
  while pos + 7 <= #data do
    local id, n = data:sub(pos, pos + 3), string.unpack("<I4", data, pos + 4)
    if id == "fmt " then _, channels, rate, bytes = string.unpack("<I2I2I4I4", data, pos + 8)
    elseif id == "data" then size = n end
    pos = pos + 8 + n + (n & 1)
  end
  return bytes > 0 and size / bytes or -1, rate, channels
end

local Source = {}
Source.__index = Source

local function position(s)
  if not s.since then return s.offset end
  local t = s.offset + (now() - s.since) * s.pitch
  if s.duration > 0 then
    if s.loop then t = t % s.duration else t = math.min(t, s.duration) end
  end
  return t
end

local function send(s, cmd) command(cmd, s.id, s.volume, s.pitch, s.loop and 1 or 0, s.file) end
local function sendSpatial(s)
  local p = s.pos
  command("sp", s.id, p[1], p[2], p[3], s.relative and 1 or 0, s.ref, s.max, s.rolloff, s.minv, s.maxv)
end
local function sendFilter(id, name, f)
  command(name and "se" or "sf", id, name and escape(name) or "", f and (f.type or "lowpass") or "",
    f and f.volume or 1, f and f.highgain or 1, f and f.lowgain or 1)
end
local function sendEffect(s, name)
  local f = s.effects[name]
  command("se", s.id, escape(name), f and 1 or 0, type(f) == "table" and f.type or "",
    type(f) == "table" and f.volume or 1, type(f) == "table" and f.highgain or 1, type(f) == "table" and f.lowgain or 1)
end
local function sendAll(s)
  if s.spatial then sendSpatial(s) end
  if s.filter then sendFilter(s.id, nil, s.filter) end
  for name in pairs(s.effects) do sendEffect(s, name) end
end
local function playing(s) return sources[s.id] ~= nil end

local function make(file, kind, duration, rate, channels)
  nextId += 1
  return setmetatable({id = nextId, file = file, kind = kind or "static", duration = duration, rate = rate,
    channels = channels, volume = 1, pitch = 1, loop = false, offset = 0, effects = {},
    pos = {0, 0, 0}, vel = {0, 0, 0}, dir = {0, 0, 0}, relative = false, spatial = channels == 1,
    ref = 1, max = 1000000, rolloff = 1, minv = 0, maxv = 1, cone = {math.pi * 2, math.pi * 2, 0}}, Source)
end

function au.newSource(a, kind)
  if type(a) == "table" or type(a) == "userdata" then
    if a.type and a:type() == "SoundData" then
      return make(H.wavfile(a), kind, a:getDuration(), a:getSampleRate(), a:getChannelCount())
    end
    if a.getFilename then a = a:getFilename() end
  end
  if type(a) ~= "string" or not hate.filesystem.getInfo(a, "file") then
    error("newSource: arquivo não encontrado: " .. tostring(a), 2)
  end
  return make(a, kind, wavInfo(a))
end

function Source:play()
  if playing(self) then return true end
  if not self.since and self.duration > 0 and self.offset >= self.duration then self.offset = 0 end
  sources[self.id] = self
  sendAll(self)
  if self.offset > 0 then command("sk", self.id, self.offset) end
  self.since = now()
  send(self, "play")
  return true
end
function Source:stop() self.since, self.offset = nil, 0; sources[self.id] = nil; send(self, "stop") end
function Source:pause()
  if not playing(self) then return end
  self.offset, self.since = position(self), nil
  sources[self.id] = nil
  send(self, "pause")
end
function Source:resume() return self:play() end
function Source:rewind() self:seek(0) end
function Source:seek(t, unit)
  if unit == "samples" then t = t / self.rate end
  self.offset = math.max(0, t)
  if self.since then self.since = now() end
  command("sk", self.id, self.offset)
end
function Source:tell(unit) local t = position(self); if unit == "samples" then return math.floor(t * self.rate) end return t end
function Source:getDuration(unit)
  if unit == "samples" and self.duration >= 0 then return math.floor(self.duration * self.rate) end
  return self.duration
end
function Source:isPlaying() return playing(self) end
local function changed(s) if playing(s) then send(s, "set") end end
function Source:setVolume(v) self.volume = math.max(0, v); changed(self) end
function Source:getVolume() return self.volume end
function Source:setPitch(v)
  assert(v > 0, "setPitch: o valor precisa ser maior que zero")
  if self.since then self.offset, self.since = position(self), now() end
  self.pitch = v; changed(self)
end
function Source:getPitch() return self.pitch end
function Source:setLooping(v) self.loop = v and true or false; changed(self) end
function Source:isLooping() return self.loop end
function Source:getType() return self.kind end
function Source:getChannelCount() return self.channels end
Source.getChannels = Source.getChannelCount
function Source:type() return "Source" end
function Source:typeOf(t) return t == "Source" or t == "Object" end
function Source:release() if playing(self) then self:stop() end return true end
function Source:clone()
  local c = make(self.file, self.kind, self.duration, self.rate, self.channels)
  for _, k in ipairs{"volume","pitch","loop","relative","ref","max","rolloff","minv","maxv","air"} do c[k] = self[k] end
  for _, k in ipairs{"pos","vel","dir","cone","filter","effects"} do c[k] = copy(self[k]) end
  return c
end

local function mono(s, name) if s.channels ~= 1 then error(name .. ": só funciona com som mono", 3) end end
local function spatialChanged(s) if playing(s) and s.spatial then sendSpatial(s) end end
function Source:setPosition(x, y, z) mono(self, "setPosition"); self.pos = {x, y, z or 0}; spatialChanged(self) end
function Source:getPosition() return table.unpack(self.pos) end
function Source:setVelocity(x, y, z) mono(self, "setVelocity"); self.vel = {x, y, z or 0} end
function Source:getVelocity() return table.unpack(self.vel) end
function Source:setDirection(x, y, z) mono(self, "setDirection"); self.dir = {x, y, z or 0} end
function Source:getDirection() return table.unpack(self.dir) end
function Source:setCone(inner, outer, gain) mono(self, "setCone"); self.cone = {inner, outer, gain or 0} end
function Source:getCone() return table.unpack(self.cone) end
function Source:setRelative(v) mono(self, "setRelative"); self.relative = v and true or false; spatialChanged(self) end
function Source:isRelative() return self.relative end
function Source:setAttenuationDistances(ref, max) mono(self, "setAttenuationDistances"); self.ref, self.max = ref, max; spatialChanged(self) end
function Source:getAttenuationDistances() return self.ref, self.max end
function Source:setRolloff(r) mono(self, "setRolloff"); self.rolloff = r; spatialChanged(self) end
function Source:getRolloff() return self.rolloff end
function Source:setVolumeLimits(a, b) self.minv, self.maxv = a, b; spatialChanged(self) end
function Source:getVolumeLimits() return self.minv, self.maxv end
function Source:setAirAbsorption(v) mono(self, "setAirAbsorption"); self.air = v end
function Source:getAirAbsorption() return self.air or 0 end

local FILTERS = {lowpass = true, highpass = true, bandpass = true}
local function checkFilter(f)
  if not FILTERS[f.type] then error("filtro desconhecido: " .. tostring(f.type), 3) end
  return copy(f)
end
function Source:setFilter(f)
  self.filter = f and checkFilter(f) or nil
  if playing(self) then sendFilter(self.id, nil, self.filter) end
  return true
end
function Source:getFilter() return copy(self.filter) end
function Source:setEffect(name, f)
  if f == false then
    self.effects[name] = nil
  else
    if not effects[name] then return false end
    self.effects[name] = type(f) == "table" and checkFilter(f) or true
  end
  if playing(self) then sendEffect(self, name) end
  return true
end
function Source:getEffect(name, filter)
  local f = self.effects[name]
  if not f then return false end
  if type(f) == "table" then
    local out = filter or {}
    for k, v in pairs(f) do out[k] = v end
    return true, out
  end
  return true
end
function Source:getActiveEffects()
  local t = {}
  for name in pairs(self.effects) do t[#t+1] = name end
  return t
end

function au.play(a, ...) for _, s in ipairs(type(a) == "table" and not a.play and a or {a, ...}) do s:play() end return true end
function au.stop(a, ...)
  if a == nil then
    for _, s in pairs(sources) do s.since, s.offset = nil, 0 end
    sources = {}
    command("stopall")
    return
  end
  for _, s in ipairs(type(a) == "table" and not a.stop and a or {a, ...}) do s:stop() end
end
function au.pause(a, ...)
  if a == nil then
    local list = {}
    for _, s in pairs(sources) do list[#list+1] = s end
    for _, s in ipairs(list) do s:pause() end
    return list
  end
  for _, s in ipairs(type(a) == "table" and not a.pause and a or {a, ...}) do s:pause() end
end
function au.getActiveSourceCount() local n = 0 for _ in pairs(sources) do n += 1 end return n end
au.getSourceCount = au.getActiveSourceCount
function au.setVolume(v) master = v; command("master", v) end
function au.getVolume() return master end

local function sendListener()
  local p, o = listener, orientation
  command("listener", p[1], p[2], p[3], o[1], o[2], o[3], o[4], o[5], o[6])
end
function au.setPosition(x, y, z)
  if x == listener[1] and y == listener[2] and (z or 0) == listener[3] then return end
  listener = {x, y, z or 0}; sendListener()
end
function au.getPosition() return table.unpack(listener) end
function au.setOrientation(fx, fy, fz, ux, uy, uz) orientation = {fx, fy, fz, ux, uy, uz}; sendListener() end
function au.getOrientation() return table.unpack(orientation) end
function au.setVelocity(x, y, z) velocity = {x, y, z or 0} end
function au.getVelocity() return table.unpack(velocity) end
function au.setDopplerScale(v) dopplerScale = v end
function au.getDopplerScale() return dopplerScale end
function au.setDistanceModel(m) distanceModel = m; command("dm", m) end
function au.getDistanceModel() return distanceModel end

local KINDS = {reverb = true, chorus = true, distortion = true, echo = true, flanger = true,
  ringmodulator = true, compressor = true, equalizer = true}
function au.setEffect(name, settings)
  if not settings then
    effects[name] = nil
    for _, s in pairs(sources) do s.effects[name] = nil end
    command("fx", escape(name), "")
    return true
  end
  if not KINDS[settings.type] then error("efeito desconhecido: " .. tostring(settings.type), 2) end
  effects[name] = copy(settings)
  local parts = {}
  for k, v in pairs(settings) do
    if type(v) == "boolean" then v = v and 1 or 0 end
    parts[#parts+1] = escape(k) .. "=" .. escape(v)
  end
  command("fx", escape(name), table.concat(parts, ";"))
  return true
end
function au.getEffect(name) return copy(effects[name]) end
function au.getActiveEffects()
  local t = {}
  for name in pairs(effects) do t[#t+1] = name end
  return t
end
function au.getMaxSceneEffects() return 64 end
function au.getMaxSourceEffects() return 16 end
function au.isEffectsSupported() return true end
function au.setMixWithSystem() return true end
function au.getRecordingDevices() return {} end

function au.beep(freq, seconds, wave, volume)
  command("beep", tonumber(freq) or 440, seconds or 0.15, wave or "square", volume or 0.3)
end

-- chamado pela IDE quando um som termina
function __audioend(id)
  local s = sources[math.floor(id)]
  if s and not s.loop then s.since, s.offset = nil, 0; sources[s.id] = nil end
end

-- ---------------------------------------------------------------- vídeo (MP4 e WebM)
hate.video = {}
local Video = {}
Video.__index = Video
local VIDEO_BASE = 2000000
local nextVideo = VIDEO_BASE

local function mp4Info(d)
  local w, h, duration = 0, 0, -1
  local m = d:find("mvhd", 1, true)
  if m then
    local scale, len
    if d:byte(m + 4) == 1 then scale, len = string.unpack(">I4I8", d, m + 24)
    else scale, len = string.unpack(">I4I4", d, m + 16) end
    if scale > 0 then duration = len / scale end
  end
  local from = 1
  while true do
    local t = d:find("tkhd", from, true)
    if not t then break end
    local size = string.unpack(">I4", d, t - 4)
    local a, b = string.unpack(">I4I4", d, t - 4 + size - 8)
    if a > 0 and b > 0 then w, h = a >> 16, b >> 16 break end
    from = t + 4
  end
  return w, h, duration
end
local function webmInfo(d)
  local function uint(pos)
    local n = (d:byte(pos) or 0) - 0x80
    if n < 1 or n > 4 then return end
    local v = 0
    for i = 1, n do v = v * 256 + d:byte(pos + i) end
    return v
  end
  local w, h = 0, 0
  local from = 1
  while true do
    local p = d:find("\xB0", from, true)
    if not p or p > 100000 then break end
    local a = uint(p + 1)
    if a then
      local q = p + 2 + (d:byte(p + 1) - 0x80)
      if d:byte(q) == 0xBA then
        local b = uint(q + 1)
        if b then w, h = a, b break end
      end
    end
    from = p + 1
  end
  local duration = -1
  local p = d:find("\x44\x89", 1, true)
  if p then
    local n = d:byte(p + 2)
    if n == 0x88 then duration = string.unpack(">d", d, p + 3) / 1000
    elseif n == 0x84 then duration = string.unpack(">f", d, p + 3) / 1000 end
  end
  return w, h, duration
end

local function vcommand(v, op, value) command("video", v.id, op, value or 0, v.file) end

function hate.graphics.newVideo(file)
  if type(file) ~= "string" then file = file:getFilename() end
  local data = hate.filesystem.read(file)
  if not data then error("newVideo: arquivo não encontrado: " .. file, 2) end
  local w, h, duration
  if data:sub(5, 8) == "ftyp" then w, h, duration = mp4Info(data)
  elseif data:sub(1, 4) == "\x1A\x45\xDF\xA3" then w, h, duration = webmInfo(data)
  else error("newVideo: use MP4 ou WebM (Ogg Theora não é suportado)", 2) end
  if w == 0 or h == 0 then error("newVideo: não consegui ler o tamanho de " .. file, 2) end
  nextVideo += 1
  local v = setmetatable({id = nextVideo, file = file, w = w, h = h, duration = duration, offset = 0}, Video)
  vcommand(v, "new")
  return v
end
hate.video.newVideoStream = hate.graphics.newVideo

local function vtime(v)
  if not v.since then return v.offset end
  local t = v.offset + now() - v.since
  if v.duration > 0 and t >= v.duration then
    v.offset, v.since = v.duration, nil
    return v.duration
  end
  return t
end
function Video:play()
  vtime(self)
  if self.since then return end
  if self.duration > 0 and self.offset >= self.duration then self:seek(0) end
  self.since = now(); vcommand(self, "play", self.offset)
end
function Video:pause() self.offset, self.since = vtime(self), nil; vcommand(self, "pause") end
function Video:seek(t) self.offset = math.max(0, t); if self.since then self.since = now() end vcommand(self, "seek", self.offset) end
function Video:rewind() self:seek(0) end
function Video:tell() return vtime(self) end
function Video:isPlaying() vtime(self); return self.since ~= nil end
function Video:getWidth() return self.w end
function Video:getHeight() return self.h end
function Video:getDimensions() return self.w, self.h end
function Video:getPixelWidth() return self.w end
function Video:getPixelHeight() return self.h end
function Video:getPixelDimensions() return self.w, self.h end
function Video:getDuration() return self.duration end
function Video:getSource() return nil end
function Video:setFilter(a, b) self.min, self.mag = a, b or a end
function Video:getFilter() return self.min or "linear", self.mag or "linear" end
function Video:type() return "Video" end
function Video:typeOf(t) return t == "Video" or t == "Drawable" or t == "Object" end
function Video:release() vcommand(self, "release"); return true end
function Video:drawSelf(x, y, r, sx, sy, ox, oy, kx, ky)
  H.draw(self.id, 0, 0, self.w, self.h, x or 0, y or 0, r or 0, sx or 1, sy or sx or 1, ox or 0, oy or 0, kx or 0, ky or 0, 0)
end
