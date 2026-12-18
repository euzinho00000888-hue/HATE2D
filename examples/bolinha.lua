-- Bolinha quicando. Toque (ou clique) para mudar a direção.
hate.window.setMode(480, 320)
local ball = {x = 100, y = 80, vx = 160, vy = 120, r = 16}

function hate.load()
  hate.graphics.setBackgroundColor(0.08, 0.05, 0.12)
end

function hate.update(dt)
  local w, h = hate.graphics.getDimensions()
  ball.x = ball.x + ball.vx * dt
  ball.y = ball.y + ball.vy * dt
  if ball.x < ball.r or ball.x > w - ball.r then ball.vx = -ball.vx end
  if ball.y < ball.r or ball.y > h - ball.r then ball.vy = -ball.vy end
  ball.x = math.max(ball.r, math.min(w - ball.r, ball.x))
  ball.y = math.max(ball.r, math.min(h - ball.r, ball.y))
end

function hate.mousepressed(x, y)
  local dx, dy = x - ball.x, y - ball.y
  local d = math.max(1, math.sqrt(dx * dx + dy * dy))
  ball.vx, ball.vy = dx / d * 200, dy / d * 200
end

function hate.draw()
  hate.graphics.setColor(1, 0.2, 0.35)
  hate.graphics.circle("fill", ball.x, ball.y, ball.r)
  hate.graphics.setColor(1, 1, 1)
  hate.graphics.print("HATE2D", 12, 12)
end
