-- Vitrine: canvas, partículas, tween, som, texto e toque.
hate.window.setMode(480, 320)
local g = hate.graphics
local star, sparks, dot
local box = {x = 20}
local hits = 0

function hate.load()
  -- uma imagem feita num canvas (também dá para usar g.newImage("nome.png"))
  dot = g.newCanvas(8, 8)
  g.setCanvas(dot)
  g.circle("fill", 4, 4, 4)
  g.setCanvas()

  star = g.newSprite({"..a..", ".aaa.", "aaaaa", ".aaa.", ".a.a."}, {a = {1, 0.85, 0.2}})

  sparks = g.newParticleSystem(dot, 300)
  sparks:setParticleLifetime(0.4, 1.2)
  sparks:setSpeed(40, 180)
  sparks:setSpread(math.pi * 2)
  sparks:setLinearAcceleration(0, 200)
  sparks:setColors(1, 0.8, 0.2, 1, 1, 0.2, 0.4, 0)

  local function go(to) hate.timer.tween(1.5, box, {x = to}, function() go(to == 20 and 420 or 20) end) end
  go(420)
  hits = tonumber(hate.filesystem.read("toques.txt")) or 0
end

function hate.update(dt)
  sparks:update(dt)
end

function hate.mousepressed(x, y)
  sparks:setPosition(x, y)
  sparks:emit(60)
  hits += 1
  hate.filesystem.write("toques.txt", hits)
  hate.audio.beep(300 + y, 0.12)
end

function hate.keypressed(key)
  if key == "space" then hate.mousepressed(240, 160) end
end

function hate.draw()
  g.setColor(0.2, 0.7, 1)
  g.rectangle("fill", box.x, 270, 40, 20)
  g.setColor(1, 1, 1)
  g.draw(star, 240, 100, hate.timer.getTime(), 10, 10, 2.5, 2.5)
  g.setBlendMode("add")
  g.draw(sparks)
  g.setBlendMode("alpha")
  g.printf("Toque na tela!  Toques salvos: " .. hits, 0, 20, 480, "center")
  g.print("FPS " .. hate.timer.getFPS(), 8, 300)
end
