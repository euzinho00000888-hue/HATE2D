-- love.thread. Os valores viajam pelos canais como texto Lua.
local H = {}
for _, n in ipairs{"ch_push","ch_pop","ch_peek","ch_demand","ch_read","ch_count","ch_clear","ch_atomic",
    "th_spawn","th_status","th_wait","th_sleep","th_clock","read","info"} do
  H[n] = _G["__h_" .. n]
end

hate.thread = {}
local Channel = {}
Channel.__index = Channel
local function channel(name) return setmetatable({name = name}, Channel) end

local function encode(v, seen, depth)
  local t = type(v)
  if t == "nil" or t == "boolean" then return tostring(v) end
  if t == "string" then return string.format("%q", v) end
  if t == "number" then
    if v ~= v then return "(0/0)" end
    if v == math.huge then return "(1/0)" end
    if v == -math.huge then return "(-1/0)" end
    return math.type(v) == "integer" and string.format("%d", v) or string.format("%a", v)
  end
  if t == "table" then
    if getmetatable(v) == Channel then return "C(" .. string.format("%q", v.name) .. ")" end
    if getmetatable(v) then error("canais só levam valores simples, tabelas e canais", 0) end
    if seen[v] or depth > 100 then error("tabela com ciclo ou funda demais", 0) end
    seen[v] = true
    local out = {}
    for k, x in pairs(v) do out[#out+1] = "[" .. encode(k, seen, depth + 1) .. "]=" .. encode(x, seen, depth + 1) end
    seen[v] = nil
    return "{" .. table.concat(out, ",") .. "}"
  end
  error("não dá para enviar um valor do tipo " .. t, 0)
end
local function pack(v)
  local ok, s = pcall(encode, v, {}, 0)
  if not ok then error(s, 3) end
  return s
end
local rawload = load
local function unpack_value(s)
  if s == nil then return nil end
  return rawload("return " .. s, "=canal", "t", {C = channel})()
end

local anonymous = 0
local prefix = tostring({})  -- distingue canais anônimos de cada thread
function hate.thread.getChannel(name) return channel("n:" .. tostring(name)) end
function hate.thread.newChannel()
  anonymous = anonymous + 1
  return channel("a:" .. prefix .. anonymous)
end
function Channel:push(v)
  if v == nil then error("push: o valor não pode ser nil", 2) end
  return H.ch_push(self.name, pack(v)) or error("push: canal cheio", 2)
end
function Channel:pop() return unpack_value(H.ch_pop(self.name)) end
function Channel:peek() return unpack_value(H.ch_peek(self.name)) end
function Channel:demand(timeout) return unpack_value(H.ch_demand(self.name, timeout or -1)) end
function Channel:supply(v, timeout) return H.ch_read(self.name, self:push(v), timeout or -1) end
function Channel:hasRead(id) return H.ch_read(self.name, id, 0) end
function Channel:getCount() return H.ch_count(self.name) end
function Channel:clear() H.ch_clear(self.name) end
function Channel:performAtomic(f, ...)
  H.ch_atomic(1)
  local r = table.pack(pcall(f, self, ...))
  H.ch_atomic(0)
  if not r[1] then error(r[2], 0) end
  return table.unpack(r, 2, r.n)
end
function Channel:type() return "Channel" end

local Thread = {}
Thread.__index = Thread
local threads = setmetatable({}, {__mode = "v"})
function hate.thread.newThread(code)
  local name = "thread"
  if not code:find("\n") and H.info(code) == "file" then name, code = code, H.read(code)
  elseif not code:find("[\n%s(=]") then error("newThread: arquivo não encontrado: " .. code, 2) end
  return setmetatable({code = code, name = name}, Thread)
end
function Thread:start(...)
  if self:isRunning() then return false end
  local args = {n = select("#", ...)}
  for i = 1, args.n do args[i] = (select(i, ...)) end
  local id, err = H.th_spawn(self.code, "@" .. self.name, pack(args))
  if not id then error(err, 2) end
  self.id = id
  threads[id] = self
  return true
end
function Thread:wait() if self.id then H.th_wait(self.id) end end
function Thread:isRunning() if not self.id then return false end return (H.th_status(self.id)) end
function Thread:getError() if self.id then local _, e = H.th_status(self.id); return e end end
function Thread:type() return "Thread" end

function __threaderror(id, message)
  local t = threads[id]
  if hate.threaderror then hate.threaderror(t, message) else print("erro na thread: " .. message) end
end

-- roda dentro da thread nova
function __thread_run(code, name, args)
  hate.timer.sleep = H.th_sleep
  hate.timer.getTime = H.th_clock
  local a = unpack_value(args)
  local chunk, err = rawload(code, name, "t", _G)
  if not chunk then error(err, 0) end
  chunk(table.unpack(a, 1, a.n))
end
