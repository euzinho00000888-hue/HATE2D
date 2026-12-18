-- Partes adicionais da API: ImageData, Mesh, Text, stencil, transformações, math, data e eventos.
local H = {}
for _, n in ipairs{"clone","getpixel","setpixel","replace","encode","triangle","stencil","point",
    "inflate","newimage","newcanvas","free","write","read","mask","audio","imagefont",
    "newshader","setshader","send","hasuniform","info",
    "mesh","freemesh","drawmesh","depth","cull","hasvertex"} do
  H[n] = _G["__h_" .. n]
end

local g = hate.graphics
local function class() local c = {}; c.__index = c; return c end

-- ---------------------------------------------------------------- shaders (GLSL interpretado na CPU)
local Shader = class()
local function source(code)
  if type(code) == "string" and not code:find("[\n{;]") and H.info(code) == "file" then return H.read(code) end
  return code
end
function g.newShader(a, b)
  local id, err
  if b then id, err = H.newshader(source(a), source(b)) else id, err = H.newshader(source(a)) end
  if not id then error(err, 2) end
  return setmetatable({id = id}, Shader)
end
function g.validateShader(_, a)
  local id, err = H.newshader(source(a))
  return id ~= nil, err
end
function Shader:send(name, ...)
  local values, image = {}, 0
  local function add(v)
    if type(v) == "number" then values[#values+1] = v
    elseif type(v) == "boolean" then values[#values+1] = v and 1 or 0
    elseif type(v) == "table" and v.id then image = v.id
    elseif type(v) == "table" then for _, x in ipairs(v) do add(x) end
    else error("send: valor inválido", 3) end
  end
  for _, v in ipairs{...} do add(v) end
  local err = H.send(self.id, name, image, table.unpack(values))
  if err then error("send: " .. err, 2) end
end
Shader.sendColor = Shader.send
function Shader:hasUniform(name) return H.hasuniform(self.id, name) end
function Shader:getWarnings() return "" end
local current
function g.setShader(s) current = s; H.setshader(s and s.id or 0) end
function g.getShader() return current end

-- ---------------------------------------------------------------- ImageData
hate.image = {}
local Data = class()
Data.__gc = function(d) if d.id then H.free(d.id) end end
local function data(id, w, h) return setmetatable({id = id, w = math.floor(w), h = math.floor(h)}, Data) end
function Data:getWidth() return self.w end
function Data:getHeight() return self.h end
function Data:getDimensions() return self.w, self.h end
function Data:getPixel(x, y)
  local r, gg, b, a = H.getpixel(self.id, x, y)
  if not r then error("getPixel: posição fora da imagem", 2) end
  return r, gg, b, a
end
function Data:setPixel(x, y, r, gg, b, a)
  if type(r) == "table" then r, gg, b, a = r[1], r[2], r[3], r[4] end
  if not H.setpixel(self.id, x, y, r, gg, b, a or 1) then error("setPixel: posição fora da imagem", 2) end
end
function Data:mapPixel(fn, x, y, w, h)
  x, y = x or 0, y or 0
  for py = y, y + (h or self.h) - 1 do
    for px = x, x + (w or self.w) - 1 do self:setPixel(px, py, fn(px, py, self:getPixel(px, py))) end
  end
end
function Data:encode(format, name)
  if format ~= "png" then error("encode: só 'png' é suportado", 2) end
  local bytes = H.encode(self.id)
  if name then H.write(name, bytes) end
  return bytes
end
function hate.image.newImageData(a, b)
  local id, w, h
  if type(a) == "string" then id, w, h = H.newimage(a)
  else
    id, w, h = H.newcanvas(a, b), a, b
  end
  if not id then error("newImageData: não deu para criar (" .. tostring(a) .. ")", 2) end
  return data(id, w, h)
end

local newImage = g.newImage
function g.newImage(source, ...)
  if getmetatable(source) ~= Data then return newImage(source, ...) end
  -- cria uma textura comum e copia os pixels
  local c = g.newCanvas(source.w, source.h)
  c.kind = "Image"
  H.replace(c.id, source.id)
  function c:replacePixels(d) H.replace(self.id, d.id) end
  return c
end
function g.newImageFont(source, glyphs, spacing)
  local d = type(source) == "string" and hate.image.newImageData(source) or source
  local id, err = H.imagefont(d.id, glyphs, spacing or 0)
  if not id then error("newImageFont: " .. err, 2) end
  return setmetatable({id = id, size = 12, lineHeight = 1}, getmetatable(g.getFont()))
end
function g.setNewImageFont(...) local f = g.newImageFont(...); g.setFont(f); return f end

local function canvasData(canvas)
  local id, w, h = H.clone(canvas.id)
  return data(id, w, h)
end
local Canvas = getmetatable(g.newCanvas(1, 1))
function Canvas:newImageData() return canvasData(self) end
function Canvas:renderTo(fn)
  local old = g.getCanvas()
  g.setCanvas(self); fn(); g.setCanvas(old)
end

local shots = {}
function g.captureScreenshot(target) shots[#shots+1] = target end
function __screenshots()
  for _, target in ipairs(shots) do
    local id, w, h = H.clone(0)
    local d = data(id, w, h)
    if type(target) == "string" then d:encode("png", target) else target(d) end
  end
  shots = {}
end

-- ---------------------------------------------------------------- Mesh
local Mesh = class()
local DEFAULT_FORMAT = {{"VertexPosition", "float", 2}, {"VertexTexCoord", "float", 2}, {"VertexColor", "byte", 4}}

-- atributos, posição de cada um dentro do vértice e valores padrão (cor = branco)
local function describe(format)
  local names, stride, at, default, layout = {}, 0, {}, {}, {}
  for _, f in ipairs(format) do
    local name, n = f[1] or f.name, f[3]
    if type(n) ~= "number" then
      n = tonumber(tostring(f[2] or f.format):match("vec(%d)$")) or 1
    end
    names[#names+1] = name
    at[name] = {stride + 1, n}
    for _ = 1, n do
      stride += 1
      default[stride] = name == "VertexColor" and 1 or 0
    end
    layout[#layout+1] = name .. ":" .. n
  end
  if not at.VertexPosition then error("newMesh: o formato precisa de VertexPosition", 3) end
  return {names = names, stride = stride, at = at, default = default, layout = table.concat(layout, ";")}
end

local function vertex(m, values)
  local v = {}
  for i = 1, m.format.stride do v[i] = values[i] or m.format.default[i] end
  return v
end

function g.newMesh(a, b, c)
  local format = DEFAULT_FORMAT
  if type(a) == "table" and type(a[1]) == "table" and type(a[1][1] or a[1].name) == "string" then
    format, a, b = a, b, c
  end
  local m = setmetatable({format = describe(format), declared = format, vertices = {},
    mode = type(b) == "string" and b or "fan", dirty = true}, Mesh)
  if type(a) == "number" then
    for i = 1, a do m.vertices[i] = vertex(m, {}) end
  elseif type(a) == "table" then
    for i, v in ipairs(a) do m.vertices[i] = vertex(m, v) end
  else
    error("newMesh: informe os vértices ou a quantidade", 2)
  end
  return m
end
local function get(m, i) return m.vertices[i] or error("Mesh: índice de vértice inválido", 3) end
function Mesh:setVertex(i, first, ...)
  get(self, i)
  self.vertices[i] = vertex(self, type(first) == "table" and first or {first, ...})
  self.dirty = true
end
function Mesh:getVertex(i) return table.unpack(get(self, i)) end
function Mesh:setVertices(list, start)
  if type(list) ~= "table" or list.s then error("setVertices: passe uma tabela de vértices", 2) end
  for i, v in ipairs(list) do self.vertices[(start or 1) + i - 1] = vertex(self, v) end
  self.dirty = true
end
local function attribute(m, index)
  local name = m.format.names[index] or error("Mesh: atributo inválido", 3)
  return m.format.at[name]
end
function Mesh:setVertexAttribute(i, index, ...)
  local v, where = get(self, i), attribute(self, index)
  local values = {...}
  for k = 1, where[2] do v[where[1] + k - 1] = values[k] or v[where[1] + k - 1] end
  self.dirty = true
end
function Mesh:getVertexAttribute(i, index)
  local where = attribute(self, index)
  return table.unpack(get(self, i), where[1], where[1] + where[2] - 1)
end
function Mesh:getVertexFormat() return self.declared end
function Mesh:getVertexCount() return #self.vertices end
function Mesh:setTexture(t) self.texture = t end
function Mesh:getTexture() return self.texture end
function Mesh:setVertexMap(a, ...) self.map = type(a) == "table" and a or a and {a, ...} or nil; self.order = nil end
function Mesh:getVertexMap() return self.map end
function Mesh:setDrawMode(m) self.mode = m; self.order = nil end
function Mesh:getDrawMode() return self.mode end
function Mesh:setDrawRange(start, count) self.start, self.count = start, count; self.order = nil end
function Mesh:release() if self.id then H.freemesh(self.id); self.id = nil; self.dirty = true end end
Mesh.__gc = Mesh.release
function Mesh:type() return "Mesh" end

-- lista de triângulos (índices a partir de 1), já com mapa e intervalo
local function triangles(m)
  local order = m.map
  if not order then
    order = {}
    for i = 1, #m.vertices do order[i] = i end
  end
  local out = {}
  local function tri(a, b, c) local n = #out; out[n+1], out[n+2], out[n+3] = a, b, c end
  local first = m.start or 1
  local last = m.count and math.min(#order, first + m.count - 1) or #order
  if m.mode == "triangles" then
    for i = first, last - 2, 3 do tri(order[i], order[i+1], order[i+2]) end
  elseif m.mode == "strip" then
    for i = first, last - 2 do
      if (i - first) % 2 == 0 then tri(order[i], order[i+1], order[i+2]) else tri(order[i+1], order[i], order[i+2]) end
    end
  else
    for i = first + 1, last - 1 do tri(order[first], order[i], order[i+1]) end
  end
  for _, i in ipairs(out) do
    if not m.vertices[i] then error("Mesh: índice de vértice inválido", 3) end
  end
  return out
end

local function upload(m)
  if m.dirty then
    local out, stride, one = {}, m.format.stride, "<" .. string.rep("f", m.format.stride)
    for i, v in ipairs(m.vertices) do out[i] = string.pack(one, table.unpack(v, 1, stride)) end
    m.id = H.mesh(m.id or 0, m.format.layout, table.concat(out))
    if m.id == 0 then m.id = nil; error("Mesh: memória de malhas esgotada", 3) end
    m.dirty, m.order = false, nil
  end
  if not m.order then
    local list = triangles(m)
    local parts = {}
    for i = 1, #list do parts[i] = string.pack("<I4", list[i] - 1) end
    m.order, m.indices = list, table.concat(parts)
  end
end

function Mesh:drawSelf(x, y, r, sx, sy, ox, oy)
  local texture = self.texture and self.texture.id or 0
  local shader = g.getShader()
  if shader and H.hasvertex(shader.id) then
    upload(self)
    H.drawmesh(self.id, texture, self.texture and self.texture.filter == "linear" and 1 or 0, self.indices,
      x or 0, y or 0, r or 0, sx or 1, sy or sx or 1, ox or 0, oy or 0)
    return
  end
  -- sem shader de vértice: desenho 2D comum
  local at = self.format.at
  local position, coord, color = at.VertexPosition, at.VertexTexCoord, at.VertexColor
  g.push()
  g.translate(x or 0, y or 0)
  g.rotate(r or 0)
  g.scale(sx or 1, sy or sx or 1)
  g.translate(-(ox or 0), -(oy or 0))
  local list = triangles(self)
  for t = 1, #list, 3 do
    local args, n = {}, 0
    for k = 0, 2 do
      local v = self.vertices[list[t+k]]
      local p = position[1]
      args[n+1], args[n+2] = v[p], position[2] > 1 and v[p+1] or 0
      args[n+3], args[n+4] = coord and v[coord[1]] or 0, coord and v[coord[1]+1] or 0
      for c = 0, 3 do args[n+5+c] = color and c < color[2] and v[color[1]+c] or 1 end
      n += 8
    end
    H.triangle(texture, table.unpack(args, 1, 24))
  end
  g.pop()
end

-- ---------------------------------------------------------------- profundidade e faces
local COMPARE = {less = 1, lequal = 2, equal = 3, gequal = 4, greater = 5, notequal = 6, never = 7, always = 8}
local depthMode, depthWrite, cullMode = "always", false, "none"
function g.setDepthMode(mode, write)
  if mode and not COMPARE[mode] then error("setDepthMode: comparação inválida: " .. tostring(mode), 2) end
  depthMode, depthWrite = mode or "always", write and true or false
  H.depth(mode and COMPARE[mode] or 0, depthWrite and 1 or 0)
end
function g.getDepthMode() return depthMode, depthWrite end
function g.setMeshCullMode(mode)
  local n = ({none = 0, back = 1, front = 2})[mode] or error("setMeshCullMode: use none, back ou front", 2)
  cullMode = mode
  H.cull(n)
end
function g.getMeshCullMode() return cullMode end

-- ---------------------------------------------------------------- Text
local Text = class()
function g.newText(font, s)
  local t = setmetatable({font = font, items = {}}, Text)
  if s then t:add(s) end
  return t
end
g.newTextBatch = g.newText
function Text:add(s, x, y) self.items[#self.items+1] = {s = s, x = x or 0, y = y or 0}; return #self.items end
function Text:addf(s, limit, align, x, y)
  self.items[#self.items+1] = {s = s, x = x or 0, y = y or 0, limit = limit, align = align}
  return #self.items
end
function Text:set(s) self.items = {}; self:add(s) end
function Text:setf(s, limit, align) self.items = {}; self:addf(s, limit, align) end
function Text:clear() self.items = {} end
function Text:setFont(f) self.font = f end
function Text:getFont() return self.font end
function Text:getWidth()
  local w = 0
  for _, i in ipairs(self.items) do
    w = math.max(w, i.limit or self.font:getWidth(type(i.s) == "table" and table.concat(i.s, "", 2) or i.s))
  end
  return w
end
function Text:getHeight() return self.font:getHeight() end
function Text:getDimensions() return self:getWidth(), self:getHeight() end
function Text:drawSelf(x, y, r, sx, sy, ox, oy)
  local old = g.getFont()
  g.setFont(self.font)
  g.push()
  g.translate(x or 0, y or 0)
  g.rotate(r or 0)
  g.scale(sx or 1, sy or sx or 1)
  g.translate(-(ox or 0), -(oy or 0))
  for _, i in ipairs(self.items) do
    if i.limit then g.printf(i.s, i.x, i.y, i.limit, i.align) else g.print(i.s, i.x, i.y) end
  end
  g.pop()
  g.setFont(old)
end

-- ---------------------------------------------------------------- stencil
local compare = {equal = 1, notequal = 2, greater = 3, gequal = 4, less = 5, lequal = 6, always = 0}
function g.setStencilTest(mode, value) H.stencil(3, mode and compare[mode] or 0, value or 0) end
function g.stencil(fn, action, value, keep)
  if not keep then H.stencil(0) end
  H.stencil(1, value or 1)
  local ok, err = pcall(fn)
  H.stencil(2)
  if not ok then error(err, 0) end
end

-- ---------------------------------------------------------------- transformações
function g.transformPoint(x, y) return H.point(x, y, 0) end
function g.inverseTransformPoint(x, y) return H.point(x, y, 1) end
function g.applyTransform(t)
  local a, b, c, d, e, f = table.unpack(t.m)
  -- decompõe a matriz afim em translação, rotação, escala e cisalhamento
  g.translate(e, f)
  local sx = math.sqrt(a * a + b * b)
  if sx == 0 then return g.scale(0, 0) end
  local angle = math.atan(b, a)
  local det = a * d - b * c
  local shear = (a * c + b * d) / (sx * sx)
  g.rotate(angle)
  g.scale(sx, det / sx)
  g.shear(det ~= 0 and shear * sx * sx / det or 0, 0)
end
function g.replaceTransform(t) g.origin(); g.applyTransform(t) end

local push, pop, stack = g.push, g.pop, {}
function g.push(kind)
  push()
  if kind == "all" then
    stack[#stack+1] = {color = {g.getColor()}, bg = {g.getBackgroundColor()}, font = g.getFont(),
      width = g.getLineWidth(), blend = g.getBlendMode(), scissor = {g.getScissor()}, canvas = g.getCanvas(),
      shader = g.getShader()}
  else
    stack[#stack+1] = false
  end
end
function g.pop()
  local s = table.remove(stack)
  pop()
  if s then
    g.setCanvas(s.canvas); g.setColor(s.color); g.setBackgroundColor(s.bg); g.setFont(s.font)
    g.setLineWidth(s.width); g.setBlendMode(s.blend); g.setScissor(table.unpack(s.scissor)); g.setShader(s.shader)
  end
end
function g.getStackDepth() return #stack end
function g.intersectScissor(x, y, w, h)
  local sx, sy, sw, sh = g.getScissor()
  if sx then
    local x2, y2 = math.min(x + w, sx + sw), math.min(y + h, sy + sh)
    x, y = math.max(x, sx), math.max(y, sy)
    w, h = math.max(0, x2 - x), math.max(0, y2 - y)
  end
  g.setScissor(x, y, w, h)
end
function g.getLineStyle() return "rough" end
function g.getLineJoin() return "none" end
local pointSize = 1
function g.setPointSize(s) pointSize = s end
function g.getPointSize() return pointSize end
function g.points(...)
  local p = type(...) == "table" and ... or {...}
  if type(p[1]) == "table" then
    for _, v in ipairs(p) do g.points(v[1], v[2]) end
    return
  end
  for i = 1, #p - 1, 2 do g.rectangle("fill", p[i] - pointSize / 2, p[i+1] - pointSize / 2, pointSize, pointSize) end
end
function g.getStats()
  return {drawcalls = 0, fps = hate.timer.getFPS(), texturememory = 0, images = 0, canvases = 0, fonts = 0}
end

-- ---------------------------------------------------------------- love.math
local m = hate.math
local Transform = class()
local function mul(a, b)
  return {a[1] * b[1] + a[3] * b[2], a[2] * b[1] + a[4] * b[2], a[1] * b[3] + a[3] * b[4],
    a[2] * b[3] + a[4] * b[4], a[1] * b[5] + a[3] * b[6] + a[5], a[2] * b[5] + a[4] * b[6] + a[6]}
end
function Transform:translate(x, y) self.m = mul(self.m, {1, 0, 0, 1, x, y}); return self end
function Transform:scale(x, y) self.m = mul(self.m, {x, 0, 0, y or x, 0, 0}); return self end
function Transform:shear(x, y) self.m = mul(self.m, {1, y, x, 1, 0, 0}); return self end
function Transform:rotate(r)
  local c, s = math.cos(r), math.sin(r)
  self.m = mul(self.m, {c, s, -s, c, 0, 0}); return self
end
function Transform:reset() self.m = {1, 0, 0, 1, 0, 0}; return self end
function Transform:apply(o) self.m = mul(self.m, o.m); return self end
function Transform:setTransformation(x, y, r, sx, sy, ox, oy, kx, ky)
  self:reset():translate(x or 0, y or 0):rotate(r or 0):scale(sx or 1, sy or sx or 1)
  return self:shear(kx or 0, ky or 0):translate(-(ox or 0), -(oy or 0))
end
function Transform:transformPoint(x, y)
  local a = self.m
  return a[1] * x + a[3] * y + a[5], a[2] * x + a[4] * y + a[6]
end
function Transform:inverseTransformPoint(x, y)
  local a = self.m
  local det = a[1] * a[4] - a[2] * a[3]
  x, y = x - a[5], y - a[6]
  return (a[4] * x - a[3] * y) / det, (a[1] * y - a[2] * x) / det
end
function Transform:clone() return setmetatable({m = {table.unpack(self.m)}}, Transform) end
function m.newTransform(...)
  local t = setmetatable({m = {1, 0, 0, 1, 0, 0}}, Transform)
  if ... then t:setTransformation(...) end
  return t
end

local Bezier = class()
function m.newBezierCurve(...)
  local p = type(...) == "table" and ... or {...}
  local points = {}
  for i = 1, #p - 1, 2 do points[#points+1] = {p[i], p[i+1]} end
  return setmetatable({points = points}, Bezier)
end
function Bezier:evaluate(t)
  local p = {}
  for i, v in ipairs(self.points) do p[i] = {v[1], v[2]} end
  for n = #p - 1, 1, -1 do
    for i = 1, n do
      p[i][1] += (p[i+1][1] - p[i][1]) * t
      p[i][2] += (p[i+1][2] - p[i][2]) * t
    end
  end
  return p[1][1], p[1][2]
end
function Bezier:render(depth)
  local n, out = 8 * (depth or 5), {}
  for i = 0, n do
    local x, y = self:evaluate(i / n)
    out[#out+1] = x; out[#out+1] = y
  end
  return out
end
function Bezier:getControlPoint(i) return table.unpack(self.points[i]) end
function Bezier:setControlPoint(i, x, y) self.points[i] = {x, y} end
function Bezier:insertControlPoint(x, y, i) table.insert(self.points, i or #self.points + 1, {x, y}) end
function Bezier:getControlPointCount() return #self.points end

local function flat(...) return type(...) == "table" and ... or {...} end
local function cross(ax, ay, bx, by, cx, cy) return (bx - ax) * (cy - ay) - (by - ay) * (cx - ax) end
function m.isConvex(...)
  local p, sign = flat(...), 0
  local n = #p // 2
  if n < 3 then return false end
  for i = 0, n - 1 do
    local a, b, c = i * 2, (i + 1) % n * 2, (i + 2) % n * 2
    local v = cross(p[a+1], p[a+2], p[b+1], p[b+2], p[c+1], p[c+2])
    if v ~= 0 then
      if sign ~= 0 and (v > 0) ~= (sign > 0) then return false end
      sign = v
    end
  end
  return true
end
function m.triangulate(...)
  local p = flat(...)
  local ids, area = {}, 0
  local n = #p // 2
  if n < 3 then error("triangulate: são precisos 3 pontos ou mais", 2) end
  local function point(i) return p[i*2-1], p[i*2] end
  for i = 1, n do
    ids[i] = i
    local x1, y1 = point(i)
    local x2, y2 = point(i % n + 1)
    area += x1 * y2 - x2 * y1
  end
  local dir, out = area >= 0 and 1 or -1, {}
  local function inside(x, y, ax, ay, bx, by, cx, cy)
    return cross(ax, ay, bx, by, x, y) * dir >= 0 and cross(bx, by, cx, cy, x, y) * dir >= 0
      and cross(cx, cy, ax, ay, x, y) * dir >= 0
  end
  while #ids > 3 do
    local found = false
    for i = 1, #ids do
      local a, b, c = ids[(i - 2) % #ids + 1], ids[i], ids[i % #ids + 1]
      local ax, ay = point(a); local bx, by = point(b); local cx, cy = point(c)
      if cross(ax, ay, bx, by, cx, cy) * dir > 0 then
        local ear = true
        for _, j in ipairs(ids) do
          if j ~= a and j ~= b and j ~= c then
            local x, y = point(j)
            if inside(x, y, ax, ay, bx, by, cx, cy) then ear = false; break end
          end
        end
        if ear then
          out[#out+1] = {ax, ay, bx, by, cx, cy}
          table.remove(ids, i)
          found = true
          break
        end
      end
    end
    if not found then error("triangulate: polígono inválido (as bordas se cruzam?)", 2) end
  end
  local ax, ay = point(ids[1]); local bx, by = point(ids[2]); local cx, cy = point(ids[3])
  out[#out+1] = {ax, ay, bx, by, cx, cy}
  return out
end
m.simplexNoise, m.perlinNoise = m.noise, m.noise
function m.gammaToLinear(c) return c <= 0.04045 and c / 12.92 or ((c + 0.055) / 1.055) ^ 2.4 end
function m.linearToGamma(c) return c <= 0.0031308 and c * 12.92 or 1.055 * c ^ (1 / 2.4) - 0.055 end

-- ---------------------------------------------------------------- love.data
hate.data = {}
local d = hate.data
local alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
local function b64(s)
  local out = {}
  for i = 1, #s, 3 do
    local a, b, c = s:byte(i, i + 2)
    local v = a << 16 | (b or 0) << 8 | (c or 0)
    local n = c and 4 or b and 3 or 2
    for k = 1, 4 do
      local x = (v >> (24 - 6 * k)) & 63
      out[#out+1] = k <= n and alphabet:sub(x + 1, x + 1) or "="
    end
  end
  return table.concat(out)
end
local function unb64(s)
  local out, v, bits = {}, 0, 0
  for ch in s:gmatch("[A-Za-z0-9+/]") do
    v, bits = ((v << 6) | (alphabet:find(ch, 1, true) - 1)) & 0xffffff, bits + 6
    if bits >= 8 then bits -= 8; out[#out+1] = string.char((v >> bits) & 255) end
  end
  return table.concat(out)
end
-- o 1º argumento "container" do LÖVE é aceito e sempre devolve uma string
function d.encode(_, format, s)
  if format == "base64" then return b64(s) end
  if format == "hex" then return (s:gsub(".", function(c) return string.format("%02x", c:byte()) end)) end
  error("love.data.encode: formato desconhecido", 2)
end
function d.decode(_, format, s)
  if format == "base64" then return unb64(s) end
  if format == "hex" then return (s:gsub("%x%x", function(h) return string.char(tonumber(h, 16)) end)) end
  error("love.data.decode: formato desconhecido", 2)
end
function d.decompress(_, format, s)
  local out, err = H.inflate(format, s)
  if not out then error("love.data.decompress: " .. err, 2) end
  return out
end
d.pack = function(_, f, ...) return string.pack(f, ...) end
d.unpack = string.unpack
d.getPackedSize = string.packsize

-- ---------------------------------------------------------------- eventos
local queue = {}
function hate.event.push(name, ...) queue[#queue+1] = {name, ...} end
function hate.event.clear() queue = {} end
function hate.event.pump() end
function hate.event.poll()
  return function()
    local e = table.remove(queue, 1)
    if e then return table.unpack(e) end
  end
end
local timers = __timers
function __timers(dt)
  local pending = queue
  queue = {}
  for _, e in ipairs(pending) do
    if e[1] == "quit" then hate.event.quit(e[2])
    elseif hate[e[1]] then hate[e[1]](table.unpack(e, 2)) end
  end
  timers(dt)
end

-- ---------------------------------------------------------------- mais funções de gráficos
local mask = {true, true, true, true}
function g.setColorMask(r, gg, b, a)
  if r == nil then r, gg, b, a = true, true, true, true end
  mask = {r, gg, b, a}
  H.mask(r and 1 or 0, gg and 1 or 0, b and 1 or 0, a and 1 or 0)
end
function g.getColorMask() return table.unpack(mask) end
local wire = false
function g.setWireframe(v) wire = v end
function g.isWireframe() return wire end
for _, name in ipairs{"rectangle", "ellipse", "polygon"} do
  local draw = g[name]
  g[name] = function(mode, ...) return draw(wire and "line" or mode, ...) end
end
function g.getPixelWidth() return g.getWidth() end
function g.getPixelHeight() return g.getHeight() end
function g.isCreated() return true end
function g.isGammaCorrect() return false end
function g.isLowPowerPreferred() return false end
function g.getRendererInfo() return "HATE2D", "software", "CPU", "CPU" end
function g.getSystemLimits() return {texturesize = 2048, pointsize = 1024, multicanvas = 1, canvasmsaa = 0} end
function g.getSupported() return {clampzero = false, lighten = false, multicanvasformats = false, glsl3 = false} end
function g.getTextureTypes() return {["2d"] = true} end
function g.getDefaultMipmapFilter() return nil, 0 end
function g.getFrontFaceWinding() return "ccw" end

-- ---------------------------------------------------------------- arquivos como objetos
local fs = hate.filesystem
local File = class()
function File:open(mode)
  self.mode, self.pos = mode, 1
  if mode == "r" then
    self.data = H.read(self.name)
    if not self.data then self.mode = "c"; return false, "arquivo não encontrado" end
  elseif mode == "w" then self.data = ""
  elseif mode == "a" then self.data = H.read(self.name) or ""
  else return false, "modo inválido" end
  return true
end
function File:read(n)
  if self.mode == "c" then self:open("r") end
  local s = (self.data or ""):sub(self.pos, n and self.pos + n - 1 or -1)
  self.pos += #s
  return s, #s
end
function File:write(s)
  if self.mode ~= "w" and self.mode ~= "a" then return false, "arquivo não está aberto para escrita" end
  self.data ..= tostring(s)
  return H.write(self.name, self.data)
end
function File:lines() return (self:read() .. "\n"):gmatch("([^\n]*)\n") end
function File:seek(p) self.pos = p + 1; return true end
function File:tell() return self.pos - 1 end
function File:getSize() return #(self.data or H.read(self.name) or "") end
function File:isOpen() return self.mode ~= "c" end
function File:close() self.mode = "c"; return true end
function File:flush() return true end
function File:getFilename() return self.name end
function fs.newFile(name, mode)
  local f = setmetatable({name = name, mode = "c", pos = 1}, File)
  if mode then
    local ok, err = f:open(mode)
    if not ok then return nil, err end
  end
  return f
end
function fs.openFile(name, mode) return fs.newFile(name, mode) end
local FileData = class()
function FileData:getString() return self.data end
function FileData:getSize() return #self.data end
function FileData:getFilename() return self.name end
function FileData:getExtension() return self.name:match("%.([^.]*)$") or "" end
function fs.newFileData(contents, name)
  if not name then name, contents = contents, H.read(contents) end
  if not contents then return nil, "arquivo não encontrado: " .. tostring(name) end
  return setmetatable({data = contents, name = name}, FileData)
end
local requirePath = "?.lua;?/init.lua"
function fs.getRequirePath() return requirePath end
function fs.setRequirePath(p) requirePath = p; package.path = p end
function fs.getSource() return "." end
function fs.getSourceBaseDirectory() return "." end
function fs.getWorkingDirectory() return "." end
function fs.getUserDirectory() return "." end
function fs.getAppdataDirectory() return "save" end
function fs.getRealDirectory(name) if fs.getInfo(name) then return "." end end
function fs.areSymlinksEnabled() return false end

-- ---------------------------------------------------------------- áudio, sistema, entrada
function hate.system.getClipboardText() return hate.system.clipboard or "" end
function hate.system.setClipboardText(s) hate.system.clipboard = tostring(s) end
function hate.system.getPowerInfo() return "unknown" end
function hate.system.getPreferredLocales() return {"pt_BR"} end
function hate.system.hasBackgroundMusic() return false end
function hate.system.openURL() return false end
function hate.system.vibrate(s) H.audio("vibrate\t" .. (s or 0.5)) end

local down = hate.keyboard
function down.getKeyFromScancode(s) return s end
function down.getScancodeFromKey(k) return k end
function down.hasScreenKeyboard() return hate.system.getOS() == "Android" end
function down.isModifierActive() return false end
function down.isScreenKeyboardVisible() return false end
function hate.mouse.isCursorSupported() return false end
function hate.mouse.isGrabbed() return false end
function hate.mouse.getRelativeMode() return false end
function hate.mouse.getGlobalPosition() return hate.mouse.getPosition() end
function hate.touch.getPressure(id) hate.touch.getPosition(id); return 1 end
function hate.touch.getDeviceType() return "touchscreen" end
function hate.touch.isMouse() return false end

local w = hate.window
function w.getMode()
  local ww, hh = g.getDimensions()
  return ww, hh, {fullscreen = false, vsync = 1, resizable = false, msaa = 0}
end
function w.getTitle() return w.title or "HATE2D" end
local setTitle = w.setTitle
function w.setTitle(t) w.title = tostring(t); setTitle(t) end
function w.getVSync() return 1 end
function w.getDisplayCount() return 1 end
function w.getDisplayName() return "HATE2D" end
function w.getDisplayOrientation()
  local ww, hh = g.getDimensions()
  return ww >= hh and "landscape" or "portrait"
end
function w.getPosition() return 0, 0, 1 end
function w.getSafeArea() return 0, 0, g.getDimensions() end
function w.getDPIScale() return 1 end
function w.getNativeDPIScale() return 1 end
function w.toPixels(x, y) return x, y end
function w.fromPixels(x, y) return x, y end
function w.isVisible() return true end
function w.isMaximized() return false end
function w.isMinimized() return false end
function w.isOccluded() return false end
function w.hasMouseFocus() return true end
function w.getFullscreenModes() local ww, hh = g.getDimensions(); return {{width = ww, height = hh}} end

local reset = g.reset
function g.reset() reset(); g.setShader(); g.setDepthMode(); g.setMeshCullMode("none") end
