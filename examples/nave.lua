-- Desvie dos blocos: setas (ou botões na tela). Espaço reinicia.
hate.window.setMode(480, 320)
local player, blocks, score, dead, wait

local ship = hate.graphics.newSprite({
  "...a...",
  "..aaa..",
  "..aba..",
  ".aaaaa.",
  "aaaaaaa",
  "a.c.c.a",
}, {a = {0.8, 0.85, 1}, b = {0.2, 0.7, 1}, c = {1, 0.6, 0.1}})

local function reset()
  player, blocks, score, dead, wait = {x = 229, y = 270}, {}, 0, false, 0
end

hate.load = reset

function hate.update(dt)
  if dead then return end
  if hate.keyboard.isDown("left") then player.x = player.x - 220 * dt end
  if hate.keyboard.isDown("right") then player.x = player.x + 220 * dt end
  player.x = math.max(0, math.min(459, player.x))
  wait, score = wait - dt, score + dt
  if wait <= 0 then
    blocks[#blocks + 1] = {x = math.random(0, 450), y = -30}
    wait = 0.45
  end
  for i = #blocks, 1, -1 do
    local b = blocks[i]
    b.y = b.y + 170 * dt
    if b.x < player.x + 21 and b.x + 30 > player.x and b.y < player.y + 18 and b.y + 30 > player.y then
      dead = true
    end
    if b.y > 320 then table.remove(blocks, i) end
  end
end

function hate.keypressed(key)
  if key == "space" and dead then reset() end
end

function hate.draw()
  hate.graphics.setColor(1, 1, 1)
  hate.graphics.draw(ship, player.x, player.y, 0, 3, 3)
  hate.graphics.setColor(1, 0.25, 0.3)
  for _, b in ipairs(blocks) do hate.graphics.rectangle("fill", b.x, b.y, 30, 30) end
  hate.graphics.setColor(1, 1, 1)
  hate.graphics.print("Pontos: " .. math.floor(score), 8, 8)
  if dead then hate.graphics.printf("Bateu! Aperte ESPAÇO", 0, 150, 480, "center") end
end
