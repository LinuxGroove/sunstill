-- A Mossback's decisions, as a pure function: what it is told in, what it decides out.
-- No state lives here (the sim's saved state is all there is), so rolling back needs
-- nothing from this VM.
function decide(vx, pause, hit_wall, at_edge, roll)
  if hit_wall or at_edge then
    vx = -vx
  end
  if roll % 240 == 0 then
    pause = 30
  end
  return vx, pause
end
