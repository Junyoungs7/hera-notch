/* 용수철 (반응 시간 · 감쇠비 → 강성 · 감쇠). 목표를 바꿔도 지금 값 · 속도에서 이어감(끊김 없음).
   루프는 움직이는 용수철이 있을 때만 rAF — 다 서면 끝(닫힌 노치 그리기 0). 움직임 줄이기면 바로 목표로. */
const RM = () => matchMedia('(prefers-reduced-motion: reduce)').matches

export class Spring {
  x: number
  t: number
  v = 0
  k = 0
  c = 0
  dirty = false
  constructor(x: number) {
    this.x = this.t = x
  }
  to(t: number, resp: number, zeta: number) {
    this.t = t
    if (RM()) return this.snap(t)
    this.k = (2 * Math.PI / resp) ** 2
    this.c = (4 * Math.PI * zeta) / resp
    wake()
  }
  snap(x: number) {
    this.x = this.t = x
    this.v = 0
    this.dirty = true
    wake()
  }
  step(dt: number) {
    this.v += (-this.k * (this.x - this.t) - this.c * this.v) * dt
    this.x += this.v * dt
  }
  get rest() {
    return Math.abs(this.x - this.t) < 0.05 && Math.abs(this.v) < 0.5
  }
}

type Group = [Spring[], () => void]
const groups = new Set<Group>()
let raf = 0
let last = 0

/** 용수철 묶음 + 그리기. 돌려준 함수로 뗀다 */
export function track(ss: Spring[], draw: () => void) {
  const g: Group = [ss, draw]
  groups.add(g)
  wake() // 붙기 전에 목표가 바뀌었을 수 있음 — 한 번 돌려서 따라잡음 (쉬고 있으면 바로 멈춤)
  return () => void groups.delete(g)
}

function wake() {
  if (raf) return
  last = performance.now()
  raf = requestAnimationFrame(tick)
}

function tick(t: number) {
  const dt = Math.max(0, Math.min(1 / 30, (t - last) / 1000))
  last = t
  let busy = false
  for (const [ss, draw] of groups) {
    if (ss.every((s) => s.rest)) {
      if (ss.some((s) => s.dirty || s.x !== s.t)) {
        ss.forEach((s) => ((s.x = s.t), (s.v = 0), (s.dirty = false)))
        draw()
      }
      continue
    }
    for (let n = 0; n < 4; n++) ss.forEach((s) => s.step(dt / 4))
    draw()
    busy = true
  }
  raf = busy ? requestAnimationFrame(tick) : 0
}
