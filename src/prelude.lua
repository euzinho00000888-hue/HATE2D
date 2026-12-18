-- API do HATE2D (compatível com um subconjunto do LÖVE). `love` é um apelido.
local H = {}
for _, n in ipairs{"color","background","clear","fill","stroke","text","push","pop","origin",
    "transform","size","setmode","title","log","quit","read","write","remove","mkdir","info",
    "list","newimage","newcanvas","free","setcanvas","draw","blend","scissor","audio","os","imagefont",
    "newfont","measure","clone","getpixel","setpixel","replace","encode","triangle","stencil",
    "point","inflate"} do
  H[n] = _G["__h_" .. n]  -- extra.lua apaga os globais depois
end

hate = {graphics = {}, keyboard = {}, mouse = {}, touch = {}, timer = {}, window = {},
        event = {}, filesystem = {}, math = {}, system = {}, audio = {}, joystick = {}, collision = {}}
love = hate
local g = hate.graphics

local function num(v, what)
  if type(v) ~= "number" then error(what .. ": esperava um número, veio " .. type(v), 3) end
  return v
end
local function nums(t, what)
  for i = 1, #t do num(t[i], what) end
  if #t > 2000 then error(what .. ": pontos demais", 3) end
  return t
end

-- cores de 0 a 1, como no LÖVE 11
local color, bg = {1,1,1,1}, {0,0,0,1}
local function rgba(r, gg, b, a)
  if type(r) == "table" then r, gg, b, a = r[1], r[2], r[3], r[4] end
  return num(r, "cor"), num(gg, "cor"), num(b, "cor"), a or 1
end
function g.setColor(...) color = {rgba(...)}; H.color(table.unpack(color)) end
function g.getColor() return table.unpack(color) end
function g.setBackgroundColor(...) bg = {rgba(...)}; H.background(table.unpack(bg)) end
function g.getBackgroundColor() return table.unpack(bg) end
function g.clear(...) if ... then H.clear(rgba(...)) else H.clear(table.unpack(bg)) end end

local lineWidth = 1
function g.setLineWidth(w) lineWidth = num(w, "setLineWidth") end
function g.getLineWidth() return lineWidth end

local function shape(mode, p)
  if mode == "fill" then H.fill(table.unpack(p))
  elseif mode == "line" then H.stroke(lineWidth, 1, table.unpack(p))
  else error("modo deve ser 'fill' ou 'line'", 3) end
end
function g.polygon(mode, ...)
  local p = type(...) == "table" and ... or {...}
  shape(mode, nums(p, "polygon"))
end
function g.rectangle(mode, x, y, w, h)
  nums({x, y, w, h}, "rectangle")
  shape(mode, {x, y, x + w, y, x + w, y + h, x, y + h})
end
function g.ellipse(mode, x, y, rx, ry, segments)
  ry = ry or rx
  nums({x, y, rx, ry}, "ellipse")
  local n = math.floor(math.max(3, math.min(segments or (12 + math.max(rx, ry) / 2), 128)))
  local p = {}
  for i = 0, n - 1 do
    local a = i / n * 2 * math.pi
    p[#p+1] = x + math.cos(a) * rx
    p[#p+1] = y + math.sin(a) * ry
  end
  shape(mode, p)
end
function g.circle(mode, x, y, r, segments) g.ellipse(mode, x, y, r, r, segments) end
function g.line(...)
  local p = type(...) == "table" and ... or {...}
  H.stroke(lineWidth, 0, table.unpack(nums(p, "line")))
end
function g.points(...)
  local p = type(...) == "table" and ... or {...}
  nums(p, "points")
  for i = 1, #p - 1, 2 do g.rectangle("fill", p[i], p[i+1], 1, 1) end
end

function g.push() H.push() end
function g.pop() H.pop() end
function g.origin() H.origin() end
function g.translate(x, y) H.transform(1, num(x, "translate"), num(y, "translate")) end
function g.scale(x, y) H.transform(2, num(x, "scale"), y or x) end
function g.rotate(r) H.transform(3, num(r, "rotate"), 0) end
function g.getWidth() return (H.size()) end
function g.getHeight() local _, h = H.size(); return h end
function g.getDimensions() return H.size() end

-- fontes TrueType (a embutida é a DejaVu Sans)
local Font = {}
Font.__index = Font
function Font:measure(s) return H.measure(self.id, self.size, s) end
function Font:getWidth(s)
  local w = 0
  for line in (tostring(s) .. "\n"):gmatch("(.-)\n") do w = math.max(w, (self:measure(line))) end
  return w
end
function Font:getHeight() local _, h = self:measure(""); return h end
function Font:getAscent() local _, _, a = self:measure(""); return a end
function Font:getDescent() return self:getAscent() - self:getHeight() end
function Font:getBaseline() return self:getAscent() end
function Font:getLineHeight() return self.lineHeight end
function Font:setLineHeight(v) self.lineHeight = v end
function Font:setFilter() end
function Font:getWrap(s, limit)
  local lines, widest = {}, 0
  for paragraph in (tostring(s) .. "\n"):gmatch("(.-)\n") do
    local line = ""
    for word in paragraph:gmatch("%S+") do
      local try = line == "" and word or line .. " " .. word
      if line ~= "" and self:measure(try) > limit then
        lines[#lines+1] = line; line = word
      else
        line = try
      end
    end
    lines[#lines+1] = line
  end
  for _, l in ipairs(lines) do widest = math.max(widest, (self:measure(l))) end
  return widest, lines
end
local fontFiles = {}
local function newFont(a, b)
  local id, size = 0, type(a) == "number" and a or type(b) == "number" and b or 12
  if type(a) == "string" then
    id = fontFiles[a]
    if not id then
      local err
      id, err = H.newfont(a)
      if not id then error("newFont '" .. a .. "': " .. (err or "fontes demais"), 2) end
      fontFiles[a] = id
    end
  end
  return setmetatable({id = id, size = size, lineHeight = 1}, Font)
end
local font = newFont(12)
g.newFont = newFont
function g.setFont(f) font = f end
function g.getFont() return font end
function g.setNewFont(...) font = newFont(...); return font end

-- texto simples ou colorido: {cor1, "a", cor2, "b"}
local function plain(s)
  if type(s) ~= "table" then return tostring(s) end
  local out = {}
  for i = 2, #s, 2 do out[#out+1] = tostring(s[i]) end
  return table.concat(out)
end
local function writeLine(s, x, y)
  g.push()
  g.translate(x, y)
  H.text(font.id, font.size, s)
  g.pop()
end

local function place(x, y, r, sx, sy, ox, oy)
  g.push()
  g.translate(x or 0, y or 0)
  if r and r ~= 0 then g.rotate(r) end
  if sx then g.scale(sx, sy or sx) end
  if ox then g.translate(-ox, -(oy or 0)) end
end
function g.print(s, x, y, r, sx, sy, ox, oy)
  place(x, y, r, sx, sy, ox, oy)
  local step = font:getHeight() * font.lineHeight
  if type(s) == "table" then
    local old, dx, row = {g.getColor()}, 0, 0
    for i = 1, #s, 2 do
      local c = s[i]
      g.setColor(c[1] * old[1], c[2] * old[2], c[3] * old[3], (c[4] or 1) * old[4])
      for piece, nl in tostring(s[i+1]):gmatch("([^\n]*)(\n?)") do
        if piece ~= "" then writeLine(piece, dx, row * step); dx += font:measure(piece) end
        if nl ~= "" then dx, row = 0, row + 1 end
      end
    end
    g.setColor(old)
  else
    local row = 0
    for line in (tostring(s) .. "\n"):gmatch("(.-)\n") do
      writeLine(line, 0, row * step)
      row += 1
    end
  end
  g.pop()
end
function g.printf(s, x, y, limit, align, r, sx, sy, ox, oy)
  num(limit, "printf")
  local _, lines = font:getWrap(plain(s), limit)
  place(x, y, r, sx, sy, ox, oy)
  for i, l in ipairs(lines) do
    local free = limit - font:measure(l)
    local dx = align == "center" and math.floor(free / 2) or align == "right" and free or 0
    writeLine(l, dx, (i - 1) * font:getHeight() * font.lineHeight)
  end
  g.pop()
end

-- imagens em pixel art feitas no próprio código
function g.newSprite(rows, palette)
  local s = {rows = rows, palette = palette or {}}
  function s:getWidth() local w = 0; for _, r in ipairs(self.rows) do w = math.max(w, #r) end; return w end
  function s:getHeight() return #self.rows end
  function s:getDimensions() return self:getWidth(), self:getHeight() end
  return s
end

-- entrada
local keys, mouse, buttons, touches = {}, {x = 0, y = 0}, {}, {}
local keyRepeat = false
function hate.keyboard.isDown(...)
  for _, k in ipairs{...} do if keys[k] then return true end end
  return false
end
function hate.mouse.getPosition() return mouse.x, mouse.y end
function hate.mouse.getX() return mouse.x end
function hate.mouse.getY() return mouse.y end
function hate.mouse.isDown(...)
  for _, b in ipairs{...} do if buttons[b] then return true end end
  return false
end
function hate.touch.getTouches()
  local t = {}
  for id in pairs(touches) do t[#t+1] = id end
  return t
end
function hate.touch.getPosition(id)
  local t = touches[id]
  if not t then error("toque inexistente", 2) end
  return t.x, t.y
end

local time, delta, fps = 0, 0, 0
function hate.timer.getTime() return time end
function hate.timer.getDelta() return delta end
function hate.timer.getFPS() return math.floor(fps + 0.5) end
function hate.timer.sleep() end
function hate.timer.step() return delta end
function hate.timer.getAverageDelta() return fps > 0 and 1 / fps or 0 end

function hate.window.setMode(w, h) H.setmode(num(w, "setMode"), num(h, "setMode")); H.color(table.unpack(color)) end
function hate.window.getMode() return H.size() end
function hate.window.setTitle(t) H.title(tostring(t)) end
function hate.event.quit(a)
  if a == "restart" then return H.quit() end
  if hate.quit and hate.quit() then return end
  H.quit()
end
function hate.filesystem.read(name) return H.read(name) end
function hate.filesystem.write(name, data) return H.write(name, tostring(data)) end
function hate.filesystem.getInfo(name) if H.read(name) then return {type = "file"} end end
hate.math.random = math.random
function hate.math.setRandomSeed(s) math.randomseed(s) end
math.randomseed()
function hate.system.getOS() return "HATE2D" end

function print(...)
  local t = table.pack(...)
  for i = 1, t.n do t[i] = tostring(t[i]) end
  H.log(table.concat(t, "\t", 1, t.n))
end

-- carregamento de código só em texto
local rawload = load
function load(chunk, name, _, env)
  if env == nil then env = _G end
  return rawload(chunk, name, "t", env)
end
dofile, loadfile = nil, nil
os = {time = os.time, clock = os.clock, date = os.date, difftime = os.difftime, getenv = function() return nil end}
local loaded = {}
package = {loaded = loaded, preload = {}, path = "?.lua;?/init.lua"}
function require(name)
  if loaded[name] ~= nil then return loaded[name] end
  local mod = name:match("^love%.(%w+)$") or name:match("^hate%.(%w+)$")
  if mod and hate[mod] then return hate[mod] end
  if name == "bit" then return bit end
  if (name == "utf8" or name == "math" or name == "string" or name == "table" or name == "coroutine") and _G[name] then return _G[name] end
  if package.preload[name] then
    loaded[name] = package.preload[name](name) or true
    return loaded[name]
  end
  local path = name:gsub("%.lua$", ""):gsub("%.", "/")
  local file = path .. ".lua"
  local src = H.read(file)
  if not src then file = path .. "/init.lua"; src = H.read(file) end
  if not src then error("módulo '" .. name .. "' não encontrado", 2) end
  local v = assert(load(src, "@" .. file))(name)
  if v == nil then v = loaded[name] or true end
  loaded[name] = v
  return v
end

local function cb(name, ...) if hate[name] then hate[name](...) end end

function __boot()
  if H.read("conf.lua") then
    require("conf")
    if hate.conf then
      local t = {window = {width = 800, height = 600, title = "HATE2D"}, modules = {}, audio = {}}
      hate.conf(t)
      if t.window then
        hate.window.setMode(t.window.width or 800, t.window.height or 600)
        hate.window.setTitle(t.window.title or "HATE2D")
      end
    end
  end
  require("main")
  cb("load", {}, {})
end

function __frame(dt)
  delta, time = dt, time + dt
  if dt > 0 then fps = fps * 0.9 + (1 / dt) * 0.1 end
  __timers(dt)
  cb("update", dt)
  g.setCanvas()
  g.setScissor()
  g.setStencilTest()
  H.stencil(0)
  H.origin()
  H.clear(table.unpack(bg))
  H.color(table.unpack(color))
  cb("draw")
  g.setCanvas()
  g.setShader()
  __screenshots()
end

function __key(down, key)
  local again = down and keys[key]
  if again and not keyRepeat then return end
  keys[key] = down or nil
  if down then cb("keypressed", key, key, again or false) else cb("keyreleased", key, key) end
end

function __mouse(kind, x, y, b, istouch)
  local dx, dy = x - mouse.x, y - mouse.y
  mouse.x, mouse.y = x, y
  b = math.floor(b)
  if kind == "md" then buttons[b] = true; cb("mousepressed", x, y, b, istouch or false, 1)
  elseif kind == "mu" then buttons[b] = nil; cb("mousereleased", x, y, b, istouch or false, 1)
  else cb("mousemoved", x, y, dx, dy, istouch or false) end
end

-- o primeiro dedo também gera eventos de mouse, como no LÖVE
local primary
function __touch(kind, id, x, y)
  local old = touches[id] or {x = x, y = y}
  local dx, dy = x - old.x, y - old.y
  if kind == "tu" then touches[id] = nil else touches[id] = {x = x, y = y} end
  local name = kind == "td" and "touchpressed" or kind == "tu" and "touchreleased" or "touchmoved"
  cb(name, id, x, y, dx, dy, 1)
  if kind == "td" and not primary then primary = id end
  if id == primary then
    __mouse(kind == "td" and "md" or kind == "tu" and "mu" or "mm", x, y, 1, true)
    if kind == "tu" then primary = nil end
  end
end

-- ---------------------------------------------------------------- imagens
local filterMin = "nearest"
function g.setDefaultFilter(min) filterMin = min end
function g.getDefaultFilter() return filterMin, filterMin end

local Texture = {}
Texture.__index = Texture
function Texture:getWidth() return self.w end
function Texture:getHeight() return self.h end
function Texture:getDimensions() return self.w, self.h end
function Texture:setFilter(min) self.filter = min end
function Texture:getFilter() return self.filter, self.filter end
function Texture:setWrap() end
function Texture:release() if self.id then H.free(self.id); self.id = nil end end
function Texture:type() return self.kind end
function Texture:typeOf(t) return t == self.kind or t == "Texture" or t == "Drawable" or t == "Object" end
Texture.__gc = Texture.release
local function texture(kind, id, w, h)
  return setmetatable({kind = kind, id = id, w = math.floor(w), h = math.floor(h), filter = filterMin}, Texture)
end

function g.newImage(name)
  if type(name) ~= "string" then error("newImage: informe o nome de um arquivo .png", 2) end
  local id, w, h = H.newimage(name)
  if not id then collectgarbage(); id, w, h = H.newimage(name) end
  if not id then error("newImage '" .. name .. "': " .. w, 2) end
  return texture("Image", id, w, h)
end
function g.newCanvas(w, h)
  local sw, sh = H.size()
  w, h = w or sw, h or sh
  local id = H.newcanvas(w, h)
  if not id then collectgarbage(); id = H.newcanvas(w, h) end
  if not id then error("newCanvas: memória de imagens esgotada", 2) end
  return texture("Canvas", id, math.max(1, math.min(w, 2048)), math.max(1, math.min(h, 2048)))
end

local canvas
function g.getCanvas() return canvas end
function g.setCanvas(c)
  if type(c) == "table" and not c.kind then c = c[1] end
  if c == canvas then return end
  if c and c.kind ~= "Canvas" then error("setCanvas: esperava um canvas", 2) end
  canvas = c
  H.setcanvas(c and c.id or 0)
end

local Quad = {}
Quad.__index = Quad
function Quad:getViewport() return self.x, self.y, self.w, self.h end
function Quad:setViewport(x, y, w, h) self.x, self.y, self.w, self.h = x, y, w, h end
function g.newQuad(x, y, w, h)
  nums({x, y, w, h}, "newQuad")
  return setmetatable({x = x, y = y, w = w, h = h}, Quad)
end

function g.draw(d, a, ...)
  if type(d) ~= "table" then error("draw: nada para desenhar", 2) end
  if d.drawSelf then return d:drawSelf(a, ...) end
  local q, x, y, r, sx, sy, ox, oy, kx, ky
  if getmetatable(a) == Quad then q = a; x, y, r, sx, sy, ox, oy, kx, ky = ...
  else x = a; y, r, sx, sy, ox, oy, kx, ky = ... end
  if d.rows then  -- sprite de newSprite
    local old = {g.getColor()}
    g.push()
    g.translate(x or 0, y or 0)
    g.rotate(r or 0)
    g.scale(sx or 1, sy or sx or 1)
    g.translate(-(ox or 0), -(oy or 0))
    for j, row in ipairs(d.rows) do
      for i = 1, #row do
        local ch = row:sub(i, i)
        if ch ~= "." and ch ~= " " then
          g.setColor(d.palette[ch] or old)
          g.rectangle("fill", i - 1, j - 1, 1, 1)
        end
      end
    end
    g.pop()
    g.setColor(old)
    return
  end
  if not d.id then error("draw: imagem inválida ou já liberada", 2) end
  if d == canvas then error("draw: um canvas não pode ser desenhado nele mesmo", 2) end
  H.draw(d.id, q and q.x or 0, q and q.y or 0, q and q.w or d.w, q and q.h or d.h,
    x or 0, y or 0, r or 0, sx or 1, sy or sx or 1, ox or 0, oy or 0, kx or 0, ky or 0,
    d.filter == "linear" and 1 or 0)
end

local Batch = {}
Batch.__index = Batch
function Batch:add(...) self.items[#self.items+1] = table.pack(...); return #self.items end
function Batch:set(i, ...) self.items[i] = table.pack(...) end
function Batch:clear() self.items = {} end
function Batch:getCount() return #self.items end
function Batch:flush() end
function Batch:drawSelf(x, y, r, sx, sy, ox, oy)
  g.push()
  g.translate(x or 0, y or 0)
  g.rotate(r or 0)
  g.scale(sx or 1, sy or sx or 1)
  g.translate(-(ox or 0), -(oy or 0))
  for _, it in ipairs(self.items) do g.draw(self.image, table.unpack(it, 1, it.n)) end
  g.pop()
end
function g.newSpriteBatch(image) return setmetatable({image = image, items = {}}, Batch) end

local Particles = {}
Particles.__index = Particles
function Particles:setPosition(x, y) self.x, self.y = x, y end
function Particles:setParticleLifetime(a, b) self.lmin, self.lmax = a, b or a end
function Particles:setEmissionRate(r) self.rate = r end
function Particles:setSpeed(a, b) self.smin, self.smax = a, b or a end
function Particles:setDirection(d) self.dir = d end
function Particles:setSpread(s) self.spread = s end
function Particles:setLinearAcceleration(a, b, c, d) self.acc = {a, b, c or a, d or b} end
function Particles:setSizes(...) self.sizes = {...} end
function Particles:setColors(...)
  local c = {...}
  if type(c[1]) ~= "table" then
    local t = {}
    for i = 1, #c, 4 do t[#t+1] = {c[i], c[i+1], c[i+2], c[i+3]} end
    c = t
  end
  self.colors = c
end
function Particles:start() self.active = true end
function Particles:stop() self.active = false end
function Particles:getCount() return #self.list end
function Particles:emit(n)
  local function between(a, b) return a + math.random() * (b - a) end
  for _ = 1, math.min(n, self.max - #self.list) do
    local a = self.dir + between(-0.5, 0.5) * self.spread
    local s = between(self.smin, self.smax)
    self.list[#self.list+1] = {x = self.x, y = self.y, vx = math.cos(a) * s, vy = math.sin(a) * s,
      ax = between(self.acc[1], self.acc[3]), ay = between(self.acc[2], self.acc[4]),
      age = 0, life = between(self.lmin, self.lmax)}
  end
end
function Particles:update(dt)
  for i = #self.list, 1, -1 do
    local p = self.list[i]
    p.age += dt
    if p.age >= p.life then table.remove(self.list, i)
    else
      p.vx += p.ax * dt; p.vy += p.ay * dt
      p.x += p.vx * dt; p.y += p.vy * dt
    end
  end
  if self.active then
    self.wait += dt * self.rate
    local n = math.floor(self.wait)
    self.wait -= n
    self:emit(n)
  end
end
local function lerp(list, t)
  local f = t * (#list - 1)
  local i = math.min(math.floor(f) + 1, #list - 1)
  return list[i], list[i+1], f - (i - 1)
end
function Particles:drawSelf(x, y)
  local old = {g.getColor()}
  g.push()
  g.translate(x or 0, y or 0)
  for _, p in ipairs(self.list) do
    local t = p.age / p.life
    local size = self.sizes[1]
    if #self.sizes > 1 then local a, b, f = lerp(self.sizes, t); size = a + (b - a) * f end
    local c = self.colors[1]
    if #self.colors > 1 then
      local a, b, f = lerp(self.colors, t)
      c = {}
      for i = 1, 4 do c[i] = (a[i] or 1) + ((b[i] or 1) - (a[i] or 1)) * f end
    end
    g.setColor(c[1] * old[1], c[2] * old[2], c[3] * old[3], (c[4] or 1) * old[4])
    g.draw(self.image, p.x, p.y, 0, size, size, self.image.w / 2, self.image.h / 2)
  end
  g.pop()
  g.setColor(old)
end
function g.newParticleSystem(image, max)
  return setmetatable({image = image, max = math.min(max or 500, 5000), list = {}, x = 0, y = 0,
    lmin = 1, lmax = 1, rate = 0, wait = 0, smin = 0, smax = 0, dir = 0, spread = 0,
    acc = {0, 0, 0, 0}, sizes = {1}, colors = {{1, 1, 1, 1}}, active = true}, Particles)
end

-- ---------------------------------------------------------------- estado gráfico
local modes, blendName = {alpha = 0, add = 1, multiply = 2, replace = 3}, "alpha"
function g.setBlendMode(m)
  if not modes[m] then error("setBlendMode: use alpha, add, multiply ou replace", 2) end
  blendName = m; H.blend(modes[m])
end
function g.getBlendMode() return blendName, "alphamultiply" end
local scissor
function g.setScissor(x, y, w, h)
  scissor = x and {x, y, w, h} or nil
  if x then H.scissor(x, y, w, h) else H.scissor() end
end
function g.getScissor() if scissor then return table.unpack(scissor) end end
function g.shear(x, y) H.transform(4, num(x, "shear"), y or 0) end
function g.reset()
  g.origin(); g.setColor(1, 1, 1, 1); g.setBackgroundColor(0, 0, 0); g.setLineWidth(1)
  g.setBlendMode("alpha"); g.setScissor(); g.setCanvas(); g.setStencilTest(); font = newFont(12)
end
function g.arc(mode, a, ...)
  local kind = "pie"
  local x, y, r, from, to, seg
  if type(a) == "string" then kind = a; x, y, r, from, to, seg = ...
  else x = a; y, r, from, to, seg = ... end
  nums({x, y, r, from, to}, "arc")
  local n = math.floor(math.max(2, math.min(seg or 32, 128)))
  local p = kind == "pie" and {x, y} or {}
  for i = 0, n do
    local t = from + (to - from) * i / n
    p[#p+1] = x + math.cos(t) * r
    p[#p+1] = y + math.sin(t) * r
  end
  if mode == "line" and kind == "open" then g.line(p) else g.polygon(mode, p) end
end
function g.isActive() return true end
function g.present() end
function g.getDPIScale() return 1 end
function g.getPixelDimensions() return g.getDimensions() end
function g.setLineStyle() end
function g.setLineJoin() end

-- ---------------------------------------------------------------- texto, roda e controle
function __textinput(t)
  t = t:gsub("%%(%x%x)", function(h) return string.char(tonumber(h, 16)) end)
  cb("textinput", t)
end
function __wheel(x, y) cb("wheelmoved", x, y) end
function hate.keyboard.setKeyRepeat(v) keyRepeat = v end
function hate.keyboard.hasKeyRepeat() return keyRepeat end
function hate.keyboard.setTextInput() end
function hate.keyboard.hasTextInput() return true end
function hate.keyboard.isScancodeDown(...) return hate.keyboard.isDown(...) end

local pads = {}
local Pad = {}
Pad.__index = Pad
function Pad:isGamepad() return true end
function Pad:getID() return self.id, self.id end
function Pad:getName() return "Controle " .. self.id end
function Pad:getGamepadAxis(a) return self.axes[a] or 0 end
function Pad:isGamepadDown(...)
  for _, b in ipairs{...} do if self.buttons[b] then return true end end
  return false
end
function hate.joystick.getJoysticks()
  local t = {}
  for i = 1, 4 do if pads[i] then t[#t+1] = pads[i] end end
  return t
end
function hate.joystick.getJoystickCount() return #hate.joystick.getJoysticks() end
function __pad(kind, id, name, value)
  id = math.floor(id)
  local pad = pads[id]
  if not pad then
    pad = setmetatable({id = id, axes = {}, buttons = {}}, Pad)
    pads[id] = pad
    cb("joystickadded", pad)
  end
  if kind == "ga" then pad.axes[name] = value; cb("gamepadaxis", pad, name, value)
  elseif kind == "gd" then pad.buttons[name] = true; cb("gamepadpressed", pad, name)
  else pad.buttons[name] = nil; cb("gamepadreleased", pad, name) end
end

-- ---------------------------------------------------------------- arquivos
local fs = hate.filesystem
function fs.append(name, data) return H.write(name, (H.read(name) or "") .. tostring(data)) end
function fs.remove(name) return H.remove(name) end
function fs.createDirectory(name) return H.mkdir(name) end
function fs.getInfo(name, filter)
  local kind = H.info(name)
  if not kind or (type(filter) == "string" and filter ~= kind) then return nil end
  local info = type(filter) == "table" and filter or {}
  info.type = kind
  info.size = kind == "file" and #H.read(name) or 0
  return info
end
function fs.exists(name) return H.info(name) ~= nil end
function fs.getDirectoryItems(dir)
  local t = {}
  for n in H.list(dir):gmatch("[^\n]+") do t[#t+1] = n end
  return t
end
function fs.lines(name)
  local data = H.read(name) or error("arquivo não encontrado: " .. name, 2)
  if data ~= "" and data:sub(-1) ~= "\n" then data ..= "\n" end
  return data:gmatch("([^\n]*)\n")
end
function fs.load(name)
  local data = H.read(name)
  if not data then return nil, "arquivo não encontrado: " .. name end
  return load(data, "@" .. name)
end
function fs.setIdentity() end
function fs.getIdentity() return "hate2d" end
function fs.getSaveDirectory() return "save" end
function fs.isFused() return false end

local function serialize(v, depth)
  if type(v) == "string" then return string.format("%q", v) end
  if type(v) == "number" or type(v) == "boolean" then return tostring(v) end
  if type(v) ~= "table" or depth > 20 then error("saveTable: valor que não dá para salvar", 0) end
  local out = {}
  for k, x in pairs(v) do out[#out+1] = "[" .. serialize(k, depth + 1) .. "]=" .. serialize(x, depth + 1) end
  return "{" .. table.concat(out, ",") .. "}"
end
function fs.saveTable(name, t) return H.write(name, "return " .. serialize(t, 0)) end
function fs.loadTable(name)
  local data = H.read(name)
  if not data then return nil end
  local f = load(data, "@" .. name, "t", {})
  return f and f()
end

-- ---------------------------------------------------------------- janela, mouse, sistema
function hate.window.getDesktopDimensions() return H.size() end
function hate.window.setFullscreen() return true end
function hate.window.getFullscreen() return false end
function hate.window.setIcon() end
function hate.window.isOpen() return true end
function hate.window.hasFocus() return true end
function hate.window.updateMode(w, h) hate.window.setMode(w, h) end
local cursor = true
function hate.mouse.setVisible(v) cursor = v end
function hate.mouse.isVisible() return cursor end
function hate.mouse.setCursor() end
function hate.mouse.getSystemCursor() end
function hate.system.getOS() return H.os() end
function hate.system.getProcessorCount() return 1 end

-- ---------------------------------------------------------------- matemática
function hate.math.newRandomGenerator(seed)
  local state = math.floor(seed or math.random(1, 1 << 40)) | 1
  local r = {}
  function r:random(a, b)
    state = state ~ (state << 13); state = state ~ (state >> 7); state = state ~ (state << 17)
    local f = (state >> 11) / (1 << 53)
    if not a then return f end
    if not b then a, b = 1, a end
    return math.floor(a + f * (b - a + 1))
  end
  function r:setSeed(s) state = math.floor(s) | 1 end
  return r
end
-- ruído de valor suave em 1D/2D, de 0 a 1
local function hash(x, y)
  local n = (x * 374761393 + y * 668265263) & 0xffffffff
  n = ((n ~ (n >> 13)) * 1274126177) & 0xffffffff
  return ((n ~ (n >> 16)) & 0xffffff) / 0xffffff
end
function hate.math.noise(x, y)
  y = y or 0
  local x0, y0 = math.floor(x), math.floor(y)
  local fx, fy = x - x0, y - y0
  fx, fy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
  local a = hash(x0, y0) + (hash(x0 + 1, y0) - hash(x0, y0)) * fx
  local b = hash(x0, y0 + 1) + (hash(x0 + 1, y0 + 1) - hash(x0, y0 + 1)) * fx
  return a + (b - a) * fy
end
function hate.math.colorFromBytes(r, g_, b, a) return r / 255, g_ / 255, b / 255, a and a / 255 end

-- ---------------------------------------------------------------- extras: colisão, timers, tween
function hate.collision.rects(x1, y1, w1, h1, x2, y2, w2, h2)
  return x1 < x2 + w2 and x2 < x1 + w1 and y1 < y2 + h2 and y2 < y1 + h1
end
function hate.collision.circles(x1, y1, r1, x2, y2, r2)
  return (x2 - x1)^2 + (y2 - y1)^2 <= (r1 + r2)^2
end
function hate.collision.point(px, py, x, y, w, h) return px >= x and py >= y and px < x + w and py < y + h end

local timers = {}
local function schedule(t) timers[#timers+1] = t; return t end
function hate.timer.after(s, fn) return schedule({left = s, fn = fn}) end
function hate.timer.every(s, fn) return schedule({left = s, every = math.max(s, 0.001), fn = fn}) end
function hate.timer.tween(s, target, goal, done)
  local from = {}
  for k in pairs(goal) do from[k] = target[k] end
  return schedule({left = s, total = s, target = target, from = from, goal = goal, fn = done})
end
function hate.timer.cancel(t) t.dead = true end
function __timers(dt)
  for i = #timers, 1, -1 do
    local t = timers[i]
    if t and not t.dead then
      t.left -= dt
      if t.goal then
        local f = math.min(1, 1 - t.left / t.total)
        for k, v in pairs(t.goal) do t.target[k] = t.from[k] + (v - t.from[k]) * f end
      end
      if t.left <= 0 then
        if t.every then t.left += t.every else t.dead = true end
        if t.fn then t.fn() end
      end
    end
  end
  for i = #timers, 1, -1 do if timers[i].dead then table.remove(timers, i) end end
end

-- ---------------------------------------------------------------- compatibilidade LuaJIT / 5.1
_VERSION = "HateLua 1.0 (Lua 5.4)"
unpack = table.unpack
loadstring = function(s, name) return load(s, name) end
table.getn = function(t) return #t end
string.gfind = string.gmatch
math.pow = function(a, b) return a ^ b end
math.atan2 = math.atan
math.ldexp = function(m, e) return m * 2.0 ^ e end
math.log10 = function(x) return math.log(x, 10) end
math.mod = math.fmod
local function i32(x)
  x = math.floor(x) & 0xffffffff
  return x >= 0x80000000 and x - 0x100000000 or x
end
local function fold(op)
  return function(a, ...)
    a = i32(a)
    for _, b in ipairs{...} do a = i32(op(a, i32(b))) end
    return a
  end
end
bit = {
  tobit = i32,
  band = fold(function(a, b) return a & b end),
  bor = fold(function(a, b) return a | b end),
  bxor = fold(function(a, b) return a ~ b end),
  bnot = function(a) return i32(~i32(a)) end,
  lshift = function(a, n) return i32((i32(a) & 0xffffffff) << (n & 31)) end,
  rshift = function(a, n) return i32((i32(a) & 0xffffffff) >> (n & 31)) end,
  arshift = function(a, n) return i32(i32(a) // (1 << (n & 31))) end,
}
