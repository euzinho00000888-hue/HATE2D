-- Física com Box2D. Toque para soltar caixas e bolas.
hate.window.setMode(480, 320)
local g = hate.graphics
local world, things, floors

local function add(x, y)
  local body = hate.physics.newBody(world, x, y, "dynamic")
  local round = math.random() < 0.5
  local shape = round and hate.physics.newCircleShape(14) or hate.physics.newRectangleShape(28, 28)
  local fixture = hate.physics.newFixture(body, shape, 1)
  fixture:setRestitution(round and 0.6 or 0.1)
  things[#things+1] = {body = body, shape = shape, color = {math.random(), 0.6, 1 - math.random() * 0.5}}
  if #things > 40 then table.remove(things, 1).body:destroy() end
end

function hate.load()
  hate.physics.setMeter(64)
  world = hate.physics.newWorld(0, 9.81 * 64)
  things, floors = {}, {}
  for _, r in ipairs{{240, 310, 480, 20, 0}, {120, 190, 180, 12, 0.3}, {370, 130, 150, 12, -0.35},
                     {-5, 160, 10, 320, 0}, {485, 160, 10, 320, 0}} do
    local body = hate.physics.newBody(world, r[1], r[2])
    body:setAngle(r[5])
    local shape = hate.physics.newRectangleShape(r[3], r[4])
    hate.physics.newFixture(body, shape)
    floors[#floors+1] = {body = body, shape = shape}
  end
  for i = 1, 8 do add(40 + i * 45, 20) end
end

function hate.update(dt) world:update(dt) end
function hate.mousepressed(x, y) add(x, y) end
function hate.keypressed(key) if key == "space" then add(math.random(40, 440), 20) end end

function hate.draw()
  g.setColor(0.45, 0.4, 0.55)
  for _, f in ipairs(floors) do g.polygon("fill", f.body:getWorldPoints(f.shape:getPoints())) end
  for _, t in ipairs(things) do
    g.setColor(t.color)
    if t.shape:getType() == "circle" then
      local x, y, a = t.body:getTransform()
      g.circle("fill", x, y, 14)
      g.setColor(0, 0, 0)
      g.line(x, y, x + math.cos(a) * 14, y + math.sin(a) * 14)
    else
      g.polygon("fill", t.body:getWorldPoints(t.shape:getPoints()))
    end
  end
  g.setColor(1, 1, 1)
  g.print("Toque para soltar objetos — física Box2D", 10, 8)
end
