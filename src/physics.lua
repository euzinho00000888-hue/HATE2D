-- love.physics (API do LÖVE 11) sobre o Box2D 3.
local P = __phys
__phys = nil
hate.physics = {}
local phys = hate.physics
local meter = 30
function phys.setMeter(m) meter = m end
function phys.getMeter() return meter end

local function class() local c = {}; c.__index = c; return c end
local World, Body, Shape, Fixture, Joint, Contact = class(), class(), class(), class(), class(), class()
local types = {static = 0, kinematic = 1, dynamic = 2}

local function points(...)
  local t = type(...) == "table" and ... or {...}
  local out = {}
  for i = 1, #t do out[i] = t[i] end
  return out
end

-- ---------------------------------------------------------------- mundo
function phys.newWorld(gx, gy, sleep)
  return setmetatable({id = P.world_new((gx or 0) / meter, (gy or 0) / meter, sleep ~= false),
    gx = gx or 0, gy = gy or 0, bodies = {}, fixtures = {}, joints = {}, callbacks = {}}, World)
end
function World:update(dt)
  local begin, ended = P.world_step(self.id, dt)
  local function fire(list, fn)
    if not fn then return end
    for _, c in ipairs(list) do
      if self.destroyed then return end
      local a, b = self.fixtures[c[1]], self.fixtures[c[2]]
      if a and b then fn(a, b, setmetatable({a = a, b = b, nx = c[3], ny = c[4]}, Contact)) end
    end
  end
  fire(begin, self.callbacks[1])
  if not self.destroyed then fire(ended, self.callbacks[2]) end
end
function World:setCallbacks(begin, ended) self.callbacks = {begin, ended} end
function World:getCallbacks() return self.callbacks[1], self.callbacks[2] end
function World:setGravity(x, y) self.gx, self.gy = x, y; P.world_gravity(self.id, x / meter, y / meter) end
function World:getGravity() return self.gx, self.gy end
function World:getBodies()
  local t = {}
  for b in pairs(self.bodies) do t[#t+1] = b end
  return t
end
function World:getBodyCount() return #self:getBodies() end
function World:rayCast(x1, y1, x2, y2, fn)
  -- do mais perto para o mais longe; fn devolve 0 ou uma fração para parar, -1 ignora, 1 continua
  local hits = P.rayall(self.id, x1 / meter, y1 / meter, x2 / meter, y2 / meter)
  table.sort(hits, function(a, b) return a[6] < b[6] end)
  local done = {}
  for _, h in ipairs(hits) do
    local fixture = self.fixtures[h[1]]
    if fixture and not done[fixture] then
      done[fixture] = true
      local r = fn(fixture, h[2] * meter, h[3] * meter, h[4], h[5], h[6])
      if r and r >= 0 and r < 1 then break end
    end
  end
end
function World:rayCastClosest(x1, y1, x2, y2)
  local s, x, y, nx, ny, f = P.raycast(self.id, x1 / meter, y1 / meter, x2 / meter, y2 / meter)
  local fixture = s and self.fixtures[s]
  if fixture then return fixture, x * meter, y * meter, nx, ny, f end
end
function World:queryBoundingBox(x1, y1, x2, y2, fn)
  for _, s in ipairs(P.query(self.id, x1 / meter, y1 / meter, x2 / meter, y2 / meter)) do
    if self.fixtures[s] and fn(self.fixtures[s]) == false then break end
  end
end
function World:destroy()
  if self.destroyed then return end
  self.destroyed = true
  for b in pairs(self.bodies) do b.destroyed = true end
  self.bodies, self.fixtures = {}, {}
  P.world_destroy(self.id)
end
function World:isDestroyed() return self.destroyed == true end

-- ---------------------------------------------------------------- corpos
function phys.newBody(world, x, y, kind)
  local k = types[kind or "static"] or error("tipo de corpo inválido: " .. tostring(kind), 2)
  local b = setmetatable({world = world, id = P.body_new(world.id, (x or 0) / meter, (y or 0) / meter, k),
    kind = kind or "static", fixtures = {}, joints = {}, gravityScale = 1,
    linearDamping = 0, angularDamping = 0}, Body)
  world.bodies[b] = true
  return b
end
local function get(b) return P.body_get(b.id) end
function Body:getPosition() local x, y = get(self); return x * meter, y * meter end
function Body:getX() return (self:getPosition()) end
function Body:getY() local _, y = self:getPosition(); return y end
function Body:getAngle() local _, _, a = get(self); return a end
function Body:getTransform() local x, y, a = get(self); return x * meter, y * meter, a end
function Body:setPosition(x, y) P.body_transform(self.id, x / meter, y / meter, self:getAngle()) end
function Body:setX(x) self:setPosition(x, self:getY()) end
function Body:setY(y) self:setPosition(self:getX(), y) end
function Body:setAngle(a) local x, y = get(self); P.body_transform(self.id, x, y, a) end
function Body:setTransform(x, y, a) P.body_transform(self.id, x / meter, y / meter, a or self:getAngle()) end
function Body:getLinearVelocity() local _, _, _, vx, vy = get(self); return vx * meter, vy * meter end
function Body:setLinearVelocity(x, y) P.body_velocity(self.id, x / meter, y / meter) end
function Body:getAngularVelocity() local _, _, _, _, _, w = get(self); return w end
function Body:setAngularVelocity(w) P.body_set(self.id, "w", w) end
function Body:getMass() local _, _, _, _, _, _, m = get(self); return m end
local function push(self, what, x, y, px, py)
  if px then P.body_set(self.id, what, x / meter, y / meter, px / meter, py / meter)
  else P.body_set(self.id, what, x / meter, y / meter) end
end
function Body:applyForce(x, y, px, py) push(self, "force", x, y, px, py) end
function Body:applyLinearImpulse(x, y, px, py) push(self, "impulse", x, y, px, py) end
function Body:applyTorque(t) P.body_set(self.id, "torque", t / meter / meter) end
function Body:applyAngularImpulse(t) P.body_set(self.id, "angular", t / meter / meter) end
function Body:setGravityScale(s) self.gravityScale = s; P.body_set(self.id, "gravity", s) end
function Body:getGravityScale() return self.gravityScale end
function Body:setFixedRotation(v) self.fixed = v; P.body_set(self.id, "rotation", v) end
function Body:isFixedRotation() return self.fixed == true end
function Body:setBullet(v) self.bullet = v; P.body_set(self.id, "bullet", v) end
function Body:isBullet() return self.bullet == true end
function Body:setLinearDamping(v) self.linearDamping = v; P.body_set(self.id, "linear", v) end
function Body:getLinearDamping() return self.linearDamping end
function Body:setAngularDamping(v) self.angularDamping = v; P.body_set(self.id, "damping", v) end
function Body:getAngularDamping() return self.angularDamping end
function Body:setAwake(v) P.body_set(self.id, "keep", v) end
function Body:setType(k) P.body_set(self.id, "y", types[k]); self.kind = k end
function Body:getType() return self.kind end
function Body:getWorld() return self.world end
function Body:getWorldPoint(x, y)
  local bx, by, a = self:getTransform()
  local c, s = math.cos(a), math.sin(a)
  return bx + x * c - y * s, by + x * s + y * c
end
function Body:getWorldPoints(...)
  local t, out = points(...), {}
  for i = 1, #t, 2 do out[i], out[i+1] = self:getWorldPoint(t[i], t[i+1]) end
  return table.unpack(out)
end
function Body:getWorldVector(x, y)
  local c, s = math.cos(self:getAngle()), math.sin(self:getAngle())
  return x * c - y * s, x * s + y * c
end
function Body:getLocalPoint(x, y)
  local bx, by, a = self:getTransform()
  local c, s, dx, dy = math.cos(a), math.sin(a), x - bx, y - by
  return dx * c + dy * s, -dx * s + dy * c
end
function Body:getFixtures()
  local t = {}
  for f in pairs(self.fixtures) do t[#t+1] = f end
  return t
end
function Body:setUserData(v) self.data = v end
function Body:getUserData() return self.data end
function Body:isDestroyed() return self.destroyed == true end
function Body:destroy()
  if self.destroyed then return end
  for _, f in ipairs(self:getFixtures()) do f:destroy() end
  for j in pairs(self.joints) do j:destroy() end
  P.body_destroy(self.id)
  self.destroyed = true
  self.world.bodies[self] = nil
end

-- ---------------------------------------------------------------- formas
local function shape(kind, t) t.kind = kind; return setmetatable(t, Shape) end
function phys.newCircleShape(a, b, c)
  if c then return shape("circle", {x = a, y = b, r = c}) end
  return shape("circle", {x = 0, y = 0, r = a})
end
function phys.newRectangleShape(a, b, c, d, angle)
  local x, y, w, h = 0, 0, a, b
  if c then x, y, w, h = a, b, c, d end
  local cos, sin, p = math.cos(angle or 0), math.sin(angle or 0), {}
  for _, v in ipairs{{-1, -1}, {1, -1}, {1, 1}, {-1, 1}} do
    local px, py = v[1] * w / 2, v[2] * h / 2
    p[#p+1] = x + px * cos - py * sin
    p[#p+1] = y + px * sin + py * cos
  end
  return shape("polygon", {points = p})
end
function phys.newPolygonShape(...) return shape("polygon", {points = points(...)}) end
function phys.newEdgeShape(x1, y1, x2, y2) return shape("edge", {points = {x1, y1, x2, y2}}) end
function phys.newChainShape(loop, ...) return shape("chain", {loop = loop, points = points(...)}) end
function Shape:getType() return self.kind end
function Shape:getPoints() return table.unpack(self.points) end
function Shape:getRadius() return self.r or 0 end
function Shape:getPoint() return self.x, self.y end

-- ---------------------------------------------------------------- fixtures
local function create(f)
  local s, b, ids = f.shape, f.body, {}
  local function add(...)
    ids[#ids+1] = P.shape_new(b.id, f.density, f.friction, f.restitution, f.sensor, f.category, f.mask, ...)
  end
  local function scaled(t, from, to)
    local out = {}
    for i = from, to do out[#out+1] = t[i] / meter end
    return table.unpack(out)
  end
  if s.kind == "circle" then add("circle", s.x / meter, s.y / meter, s.r / meter)
  elseif s.kind == "polygon" then add("polygon", scaled(s.points, 1, #s.points))
  elseif s.kind == "edge" then add("edge", scaled(s.points, 1, 4))
  else
    local p = s.points
    for i = 1, #p - 3, 2 do add("edge", scaled(p, i, i + 3)) end
    if s.loop and #p >= 6 then add("edge", p[#p-1] / meter, p[#p] / meter, p[1] / meter, p[2] / meter) end
  end
  f.ids = ids
  for _, id in ipairs(ids) do b.world.fixtures[id] = f end
end
local function release(f)
  for _, id in ipairs(f.ids) do
    f.body.world.fixtures[id] = nil
    P.shape_destroy(id)
  end
end
function phys.newFixture(body, s, density)
  local f = setmetatable({body = body, shape = s, density = density or 1, friction = 0.2,
    restitution = 0, sensor = false, category = 1, mask = 0xffff}, Fixture)
  create(f)
  body.fixtures[f] = true
  return f
end
local function setting(name, field, what)
  Fixture["set" .. name] = function(f, v)
    f[field] = v
    for _, id in ipairs(f.ids) do P.shape_set(id, what, v) end
  end
  Fixture["get" .. name] = function(f) return f[field] end
end
setting("Friction", "friction", "friction")
setting("Restitution", "restitution", "restitution")
setting("Density", "density", "density")
function Fixture:setSensor(v) release(self); self.sensor = v and true or false; create(self) end
function Fixture:isSensor() return self.sensor end
local function filter(f) for _, id in ipairs(f.ids) do P.shape_set(id, "filter", f.category, f.mask) end end
local function bits(...)
  local v = 0
  for _, n in ipairs{...} do v = v | (1 << (n - 1)) end
  return v
end
function Fixture:setCategory(...) self.category = bits(...); filter(self) end
function Fixture:setMask(...) self.mask = 0xffff & ~bits(...); filter(self) end
function Fixture:getBody() return self.body end
function Fixture:getShape() return self.shape end
function Fixture:setUserData(v) self.data = v end
function Fixture:getUserData() return self.data end
function Fixture:testPoint(x, y)
  for _, id in ipairs(self.ids) do
    if P.shape_test(id, x / meter, y / meter) then return true end
  end
  return false
end
function Fixture:isDestroyed() return self.destroyed == true end
function Fixture:destroy()
  if self.destroyed or self.body.destroyed then return end
  release(self)
  self.destroyed = true
  self.body.fixtures[self] = nil
end

function Contact:getNormal() return self.nx, self.ny end
function Contact:getFixtures() return self.a, self.b end

-- ---------------------------------------------------------------- juntas
local function joint(kind, a, b, collide, ...)
  local j = setmetatable({kind = kind, a = a, b = b,
    id = P.joint_new(kind, a.id, b.id, collide or false, ...)}, Joint)
  a.joints[j], b.joints[j] = true, true
  return j
end
function phys.newDistanceJoint(a, b, x1, y1, x2, y2, collide)
  return joint("distance", a, b, collide, x1 / meter, y1 / meter, x2 / meter, y2 / meter)
end
function phys.newRevoluteJoint(a, b, x, y, collide) return joint("revolute", a, b, collide, x / meter, y / meter) end
function phys.newWeldJoint(a, b, x, y, collide) return joint("weld", a, b, collide, x / meter, y / meter) end
function phys.newPrismaticJoint(a, b, x, y, ax, ay, collide)
  return joint("prismatic", a, b, collide, x / meter, y / meter, ax, ay)
end
function phys.newMouseJoint(body, x, y)
  local ground = phys.newBody(body.world, x, y, "static")
  local j = joint("mouse", ground, body, false, x / meter, y / meter)
  j.ground = ground
  return j
end
function Joint:setTarget(x, y) P.joint_target(self.id, x / meter, y / meter) end
function Joint:getBodies() return self.a, self.b end
function Joint:isDestroyed() return self.destroyed == true end
function Joint:destroy()
  if self.destroyed then return end
  self.destroyed = true
  self.a.joints[self], self.b.joints[self] = nil, nil
  if not self.a.destroyed and not self.b.destroyed then P.joint_destroy(self.id) end
  if self.ground then self.ground:destroy() end
end

-- ---------------------------------------------------------------- mais juntas e atalhos
function phys.newRopeJoint(a, b, x1, y1, x2, y2, max, collide)
  return joint("rope", a, b, collide, x1 / meter, y1 / meter, x2 / meter, y2 / meter, max / meter)
end
function phys.newWheelJoint(a, b, x, y, ax, ay, collide)
  return joint("wheel", a, b, collide, x / meter, y / meter, ax, ay)
end
function phys.newMotorJoint(a, b, correction, collide) return joint("motor", a, b, collide, correction or 0.3, 0) end
function phys.newFrictionJoint(a, b, x, y, collide) return joint("friction", a, b, collide, 0, 0) end

local function ready(world, kind, x, y, s)
  local body = phys.newBody(world, x, y, kind)
  phys.newFixture(body, s)
  return body
end
function phys.newCircleBody(world, kind, x, y, r) return ready(world, kind, x, y, phys.newCircleShape(r)) end
function phys.newRectangleBody(world, kind, x, y, w, h, angle)
  local body = ready(world, kind, x, y, phys.newRectangleShape(w, h))
  if angle then body:setAngle(angle) end
  return body
end
function phys.newPolygonBody(world, kind, ...) return ready(world, kind, 0, 0, phys.newPolygonShape(...)) end
function phys.newEdgeBody(world, kind, x1, y1, x2, y2) return ready(world, kind, 0, 0, phys.newEdgeShape(x1, y1, x2, y2)) end
function phys.newChainBody(world, kind, loop, ...) return ready(world, kind, 0, 0, phys.newChainShape(loop, ...)) end

local function mass(a, b)
  local x, y = a:getMass(), b and b:getMass() or 0
  if x > 0 and y > 0 then return x * y / (x + y) end
  return x > 0 and x or y
end
function phys.computeLinearFrequency(k, a, b) local m = mass(a, b); return m > 0 and math.sqrt(k / m) / (2 * math.pi) or 0 end
function phys.computeLinearStiffness(hz, ratio, a, b)
  local m, w = mass(a, b), 2 * math.pi * hz
  return m * w * w, 2 * m * ratio * w
end
