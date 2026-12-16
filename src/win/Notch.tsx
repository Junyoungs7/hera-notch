import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { isTauri, linkApply, onEvent, openPath, openSettings, reportHitRects, shelfFolder, useValue } from '../data/api'
import { fetchWeather, geocode, type Weather } from '../surfaces/Fx'
import { ICONS } from './notchIcons'
import { Spring, track } from './spring'
import '../styles/notch.css'

/* 노치 (?surface=notch) — 겉모습 = OFA agent_talk/hera-notch-v2.html 확정 조합(계획서 9절 7):
   B 완전 글라스(막 78%) · 켜진 기기 = 동그라미 · 키캡 누름 · 파랑 하나 · 움직임 v1 7가지.
   Rust watch 루프가 머묾 · 단축키를 보고 'notch' {open, instant, focus, place} 를 보낸다. 판 모양은 매 프레임 notch_shape 로 창 영역에(창 뒤 흐림이 그 모양만).
   시안 보기: index.html?surface=notch&open=1(&view=set|recv|ask|mini)(&place=left) — Tauri 없으면 가짜 모니터 · 기기 */
type Place = 'top' | 'left' | 'right'
type View = 'main' | 'set' | 'recv' | 'ask' | 'done' | 'mini'
/** 기기 키 (Rust notch_devices) — on = 지금 이어짐 */
type Dev = { id: string; name: string; kind: 'pc' | 'mac' | 'phone'; on: boolean }
/** 노치 알림 (Rust notch::Alert) — key: ask = 허락 id · pair = link|people · recv = 파일 경로. age = 들어온 뒤 ms */
type Al = { seq: number; kind: string; title: string; sub: string; key: string; danger: boolean; age: number; folded: boolean }
const STICKY = (a: Al) => a.kind === 'ask' || a.kind === 'pair'
const FOLD_MS = 6000 // 허락 알림은 6초 뒤 "허락 N" 으로 접힘
/** 받은 파일 "열기"가 실행이 되는 종류 — 이건 폴더만 보여 줌 */
const RISKY = /\.(exe|com|scr|bat|cmd|ps1|vbs|vbe|js|jse|wsf|msi|msp|lnk|url|hta|cpl|jar|reg)$/i
const DEV_ICON = { pc: 'monitor', mac: 'laptop', phone: 'smartphone' } as const
const MOCK_DEVS: Dev[] = [{ id: 'a', name: 'MAC-MINI', kind: 'mac', on: true }, { id: 'b', name: '하늘-폰', kind: 'phone', on: true }, { id: 'c', name: '회의실-PC', kind: 'pc', on: false }]
/** 시험판 · 시안의 가짜 알림 장면 */
const DEMO_AL: Record<string, Al> = {
  recv: { seq: -1, kind: 'recv', title: '사진 2.4 MB', sub: '하늘-폰', key: '', danger: false, age: 0, folded: false },
  ask: { seq: -2, kind: 'ask', title: 'npm install', sub: 'MAC-MINI', key: 'code-demo', danger: false, age: 0, folded: false },
  mini: { seq: -2, kind: 'ask', title: 'npm install', sub: 'MAC-MINI', key: 'code-demo', danger: false, age: 0, folded: true },
}
type Mon = [string, [number, number, number, number], number, boolean]
const q = new URLSearchParams(location.search)
/** 가짜 기기 · 알림 장면 = 브라우저 시안과 시험판(--sim)만. 진짜 기기 · 알림은 W3 */
const DEMO = !isTauri || q.has('sim')
const MOCK_MONS: Mon[] = [['DISPLAY1', [0, 0, 1920, 1080], 1, true], ['DISPLAY2', [1920, 0, 2560, 1440], 1.5, false]]
// ponytail: 맥은 위 자리면 하드웨어 노치에 붙는 먹색 판으로 본다. 외장 모니터(노치 없음) 구분은 맥 단계(NSScreen.safeAreaInsets)
const SOLID_MAC = navigator.userAgent.includes('Mac')
const R = 22 // 판 모서리
const PAD = 2 // 창 영역 여유(논리 px) — 둥근 모서리 계단을 판 밖 투명 화소로
const GAP = 8 // 화면 끝과 판 사이

const Ic = ({ n, s }: { n: string; s?: boolean }) => <svg className={s ? 'i s' : 'i'} viewBox="0 0 24 24" aria-hidden="true" dangerouslySetInnerHTML={{ __html: ICONS[n] }} />
const SPARKS = <span className="sp" aria-hidden="true">{[0, 60, 120, 180, 240, 300].map((a) => <i key={a} style={{ ['--a' as string]: `${a}deg` }} />)}</span>

/** 고르기(머무는 시간 · 자리): 채움이 미끄러져 옮겨감 — 가는 쪽 끝은 빠르게, 뒤 끝은 늦게 */
function Seg<T extends string | number>({ opts, value, set, label }: { opts: readonly (readonly [T, string])[]; value: T; set: (v: T) => void; label: string }) {
  const box = useRef<HTMLDivElement>(null)
  const hl = useRef<HTMLSpanElement>(null)
  const sp = useRef<[Spring, Spring]>([new Spring(0), new Spring(0)])
  useLayoutEffect(() => {
    const [L, Rr] = sp.current
    return track([L, Rr], () => hl.current && ((hl.current.style.left = `${L.x}px`), (hl.current.style.width = `${Math.max(10, Rr.x - L.x)}px`)))
  }, [])
  const first = useRef(true)
  useLayoutEffect(() => {
    const b = box.current?.querySelector<HTMLElement>('[aria-pressed=true]')
    if (!b) return
    const [l, r] = [b.offsetLeft, b.offsetLeft + b.offsetWidth]
    const [L, Rr] = sp.current
    if (first.current) return void ((first.current = false), L.snap(l), Rr.snap(r))
    const right = l > L.t
    ;(right ? Rr : L).to(right ? r : l, 0.2, 0.9)
    ;(right ? L : Rr).to(right ? l : r, 0.42, 0.75)
  }, [value])
  return (
    <div className="seg" role="group" aria-label={label} ref={box}>
      <span className="hl" ref={hl} />
      {opts.map(([v, t]) => (
        <button key={String(v)} className="sg" aria-pressed={value === v} onClick={() => set(v)}>{t}</button>
      ))}
    </div>
  )
}

/** 모니터 그림: 실제 배치를 216×40 칸 안에 맞춘다 */
function MonPick({ mons, choice, set }: { mons: Mon[]; choice: string; set: (v: string) => void }) {
  if (!mons.length) return <div className="mons" />
  const [x0, y0] = [Math.min(...mons.map((m) => m[1][0])), Math.min(...mons.map((m) => m[1][1]))]
  const [x1, y1] = [Math.max(...mons.map((m) => m[1][0] + m[1][2])), Math.max(...mons.map((m) => m[1][1] + m[1][3]))]
  const k = Math.min(200 / (x1 - x0), 40 / (y1 - y0))
  const [ox, oy] = [8 + (200 - (x1 - x0) * k) / 2, 8 + (40 - (y1 - y0) * k) / 2]
  const known = mons.some((m) => m[0] === choice) // 고른 모니터가 빠졌으면 Rust 처럼 주 모니터
  const picked = (m: Mon) => choice !== 'mouse' && (choice === m[0] || (!known && m[3]))
  return (
    <div className="mons" role="group" aria-label="모니터">
      {mons.map((m, i) => (
        <button key={m[0]} className="nmon" aria-pressed={picked(m)} aria-label={`모니터 ${i + 1}${m[3] ? ' (주 모니터)' : ''}`} onClick={() => set(m[0])}
          style={{ left: ox + (m[1][0] - x0) * k + 2, top: oy + (m[1][1] - y0) * k + 2, width: m[1][2] * k - 4, height: m[1][3] * k - 4 }}>
          {i + 1}
        </button>
      ))}
    </div>
  )
}

/** 꾸미기가 켜져 있을 때만: 날씨(30분마다) → fx.weather · fx.coords (Rust 가 비·눈 시작에 효과를 띄운다). W4: 트레이 패널에서 옮김 — 노치 창은 늘 떠 있다 */
function useWeather() {
  const [deco] = useValue('deco.enabled', false)
  const [city] = useValue('fx.city', '서울')
  const [, setWeather] = useValue<Weather | null>('fx.weather', null)
  const [coords, setCoords] = useValue<[number, number] | null>('fx.coords', null)
  const coordsNow = useRef(coords)
  coordsNow.current = coords
  useEffect(() => {
    if (!isTauri || !deco) return
    let live = true, t = 0
    const tick = () => {
      geocode(city)
        .then((c) => (live && String(c) !== String(coordsNow.current) && setCoords(c), fetchWeather(c)))
        .then((w) => live && setWeather(w), () => {})
      t = window.setTimeout(tick, 30 * 60_000)
    }
    tick()
    return () => ((live = false), clearTimeout(t))
  }, [deco, city])
}

export function NotchWin() {
  useWeather()
  const [open, setOpen] = useState(!isTauri && q.has('open'))
  const [storedPlace, setPlace] = useValue<Place>('notch.place', 'top')
  // 창이 실제로 있는 자리(Rust 가 알림) — 알림은 옆 자리여도 위에 연다. 저장은 안 함(설정만 저장)
  const [evPlace, setEvPlace] = useState<Place | null>(null)
  const place: Place = !isTauri && q.get('place') ? (q.get('place') as Place) : (evPlace ?? storedPlace)
  const [view, setView] = useState<View>((q.get('view') as View) || 'main')
  const [cap, setCap] = useState<{ t: string; y: number } | null>(null)
  const [oldCap, setOldCap] = useState('')
  const prevCap = useRef('')
  const [enter, setEnter] = useState(false)
  const [devList, setDevs] = useState<Dev[]>(DEMO ? MOCK_DEVS : [])
  const devs = [...devList.filter((d) => d.on), ...devList.filter((d) => !d.on)].slice(0, 3) // 이어진 것부터 3개
  const [cross, setCross] = useValue('link.cross', true)
  const [askAlerts, setAskAlerts] = useValue('notch.askAlerts', true)
  const [alerts, setAlerts] = useState<Al[]>([])
  const seen = useRef(new Map<number, number>()) // 묻는 알림 seq → 처음 카드로 보인 때(Date.now) — 6초 접힘 · 0.5초 누름 막이
  const [expand, setExpand] = useState(false) // 접힌 "허락 N" 위에 커서 → 펼침
  const [done, setDone] = useState<{ t: string; ok: boolean } | null>(null)
  const [foldN, tickFold] = useState(0)
  const [pulse, setPulse] = useState('')
  const [mons, setMons] = useState<Mon[]>(isTauri ? [] : MOCK_MONS)
  const [choice, setChoice] = useValue('notch.monitor', '')
  const [dwell, setDwell] = useValue('notch.dwell', 250)
  const body = useRef<HTMLDivElement>(null)
  const nc = useRef<HTMLDivElement>(null)
  const capEl = useRef<HTMLDivElement>(null)
  const focusMode = useRef(false)
  const [rev, bump] = useState(0)
  const instant = useRef(false)
  const side = place !== 'top'
  const solid = SOLID_MAC && !side
  // 판 크기 용수철: 가로(W) · 세로(H). 닫힘 = 끝에 붙은 씨앗
  const seed = (): [number, number] => (side ? [0, 120] : [120, 0])
  const sp = useRef<[Spring, Spring] | null>(null)
  if (!sp.current) sp.current = [new Spring(seed()[0]), new Spring(seed()[1])]

  /** 판 모양 → 창 영역(물리 px). 이름 쪽지(옆 자리)도 같이 */
  const lastShape = useRef('')
  const sendShape = (closed = false) => {
    if (!isTauri || !body.current) return
    const k = devicePixelRatio
    // 창 영역은 화소 단위로 잘라(부드러운 가장자리 없음) CSS 판보다 2px 넓게 — 경계가 투명 화소 위를 지나가
    // 보이는 모서리는 웹뷰가 그린 매끈한 곡선 그대로(같은 간격만큼 반지름도 키움 = 판 둘레와 평행). 넓힌 띠 2px 는 클릭이 아래로 안 감
    const part = (e: HTMLElement, r: number) => {
      const b = e.getBoundingClientRect()
      const rr = Math.min(r, b.width / 2, b.height / 2)
      return [(b.x - PAD) * k, (b.y - PAD) * k, (b.width + PAD * 2) * k, (b.height + PAD * 2) * k, (rr + PAD) * k]
    }
    const parts = closed || body.current.offsetHeight < 1 || body.current.offsetWidth < 1 ? [] : [part(body.current, solid ? 0 : R)]
    if (parts.length && capEl.current?.classList.contains('on')) parts.push(part(capEl.current, 14))
    const key = JSON.stringify(parts)
    if (key !== lastShape.current) void invoke('notch_shape', { parts: (lastShape.current = key, parts) })
  }

  useEffect(() => {
    const [W, H] = sp.current!
    return track([W, H], () => {
      const e = body.current
      if (!e) return
      e.style.width = `${Math.max(0, W.x)}px`
      e.style.height = `${Math.max(0, H.x)}px`
      const gone = e.classList.contains('out') && (side ? W.x : H.x) < 0.5
      e.style.opacity = gone ? '0' : ''
      sendShape(gone)
    })
  }, [side])

  useEffect(() => {
    if (!isTauri) return
    const offs = [
      onEvent<{ open: boolean; instant?: boolean; focus?: boolean; place?: Place }>('notch', (p) => {
        // 자리(place)는 store 로만 따라감(useValue) — 여기서 되쓰면 빨리 두 번 바꿀 때 옛 값이 이길 수 있음
        instant.current = !!p.instant
        focusMode.current = !!p.focus
        setEvPlace(p.place ?? null) // 닫힘 때도 그 자리 그대로 — 닫히는 움직임이 옛 자리에서 끝나게(다음 열림이 새 자리를 줌)
        setOpen(p.open)
      }),
      onEvent<View>('notch-demo', (v) => setView(v)),
      onEvent<Al[]>('notch-alerts', takeAlerts),
    ]
    void invoke<Al[]>('notch_alerts').then(takeAlerts)
    // 기기 키: 연결 · 폰 소식이 오면 다시 읽음
    const loadDevs = () => void invoke<Dev[]>('notch_devices').then(setDevs, () => {})
    loadDevs()
    // link-files 는 전송 중 0.1초마다라 뺌
    for (const ev of ['link-devices', 'link-status', 'mobile']) offs.push(onEvent(ev, loadDevs))
    // 창이 옮겨지며 크기 · 배율이 바뀌면 클릭 자리 · 판 모양을 다시 잼
    const re = () => bump((n) => n + 1)
    addEventListener('resize', re)
    return () => (offs.forEach((o) => o()), removeEventListener('resize', re))
  }, [])
  // 다른 창을 누르면(키보드로 연 동안) 닫음
  useEffect(() => {
    const blur = () => focusMode.current && open && void invoke('notch_close')
    addEventListener('blur', blur)
    return () => removeEventListener('blur', blur)
  }, [open])
  useEffect(() => {
    // 바로 열기(단축키)는 차례 떠오름 없이 — 레이아웃 효과가 먼저 돌아 snap 한 뒤 여기서 지움
    const inst = instant.current
    instant.current = false
    if (!open) return (setView((v) => (DEMO && q.get('view') && !isTauri ? v : 'main')), setCap(null))
    if (inst) return
    setEnter(true)
    const t = setTimeout(() => setEnter(false), 1000)
    return () => clearTimeout(t)
  }, [open])
  useEffect(() => {
    if (view === 'set' && isTauri) void invoke<Mon[]>('notch_monitors').then(setMons)
  }, [view])

  // 내용을 재서 판 크기로 — 열 때: 끝을 따라 먼저 벌어지고 바깥으로는 무르게 떨어짐. 상태 사이: 둘 다 0.38초. 닫을 때: 내용 먼저, 몸통은 튐 없이 빨려 들어감
  useEffect(() => setCap(null), [place]) // 이름 쪽지 자리(y)는 옛 배치에서 잰 값
  // 내용 크기가 바뀌면(알림 글이 세 줄로 펼쳐짐 · 글꼴이 늦게 옴 등) 판을 다시 맞춤
  useEffect(() => {
    if (!nc.current) return
    const ro = new ResizeObserver(() => bump((n) => n + 1))
    ro.observe(nc.current)
    return () => ro.disconnect()
  }, [])
  const shown = useRef(false)
  const lastSide = useRef(side)
  useLayoutEffect(() => {
    const [W, H] = sp.current!
    const moved = lastSide.current !== side
    lastSide.current = side
    nc.current?.querySelectorAll<HTMLElement>('.it').forEach((x, i) => x.style.setProperty('--i', String(i)))
    if (!open || !nc.current) {
      shown.current = false
      const [sw, sh] = seed()
      // 닫힌 채 자리가 바뀜(시작 때 store 를 읽음 포함) — 새 씨앗으로 바로 (움직이면 닫힌 동안 판이 보임)
      if (moved) return void (W.snap(sw), H.snap(sh))
      const t = setTimeout(() => (W.to(sw, 0.26, 1), H.to(sh, 0.26, 1)), 60)
      return () => clearTimeout(t)
    }
    const [w, h] = [nc.current.offsetWidth, nc.current.offsetHeight]
    if (instant.current) {
      W.snap(w)
      H.snap(h)
    } else if (!shown.current) {
      const [along, out] = side ? [H, W] : [W, H]
      const [ta, to] = side ? [h, w] : [w, h]
      along.to(ta, 0.34, 0.86)
      out.to(to, 0.46, 0.9)
    } else {
      W.to(w, 0.38, 0.88)
      H.to(h, 0.38, 0.88)
    }
    shown.current = true
    if (instant.current && focusMode.current) requestAnimationFrame(() => nc.current?.querySelector<HTMLElement>('button')?.focus())
    // 클릭 받는 자리 = 다 펼친 판(움직이는 중간 크기 말고 끝 크기)
    const [x, y] = side ? [place === 'left' ? GAP : innerWidth - GAP - w, (innerHeight - h) / 2] : [(innerWidth - w) / 2, solid ? 0 : GAP]
    reportHitRects([new DOMRect(x, y, w, h)])
    sendShape() // 크기가 그대로인 채 자리만 바뀌면(왼쪽 ↔ 오른쪽) 용수철이 안 움직여 그리기가 없음
  }, [open, view, mons, place, devs.length, rev, alerts, done, expand, foldN])
  useEffect(() => {
    sendShape() // 닫히는 중이면 그리기(용수철)가 빈 영역을 정함
    // 이름 줄 바꿈: 옛 글은 흐려지며 위로, 새 글은 아래에서 또렷하게
    const was = prevCap.current
    prevCap.current = cap?.t ?? ''
    if (!was || was === prevCap.current) return
    setOldCap(was)
    const t = setTimeout(() => setOldCap(''), 160)
    return () => clearTimeout(t)
  }, [cap])

  const hover = (t: string) => ({
    onPointerEnter: (e: React.PointerEvent) => setCap({ t, y: (e.currentTarget as HTMLElement).getBoundingClientRect().top }),
    onPointerLeave: () => setCap(null),
    onFocus: (e: React.FocusEvent) => setCap({ t, y: (e.currentTarget as HTMLElement).getBoundingClientRect().top }),
    onBlur: () => setCap(null),
  })
  function takeAlerts(list: Al[]) {
    const m = seen.current
    for (const k of [...m.keys()]) if (!list.some((a) => a.seq === k)) m.delete(k)
    setAlerts(list)
  }
  // 묻는 알림이 카드로 처음 보인 때를 적고, 6초 되는 때 한 번 다시 그려 접음(쌓여 있다 늦게 보여도 6초는 보임)
  const transient = alerts.find((a) => !STICKY(a))
  const sticky = alerts.filter(STICKY)
  const showing = open && !done && !transient && sticky[0] && !sticky[0].folded ? sticky[0].seq : null
  useEffect(() => {
    if (showing === null) return
    if (!seen.current.has(showing)) seen.current.set(showing, Date.now())
    const left = FOLD_MS - (Date.now() - seen.current.get(showing)!)
    if (left <= 0) return
    const t = setTimeout(() => tickFold((n) => n + 1), left + 20)
    return () => clearTimeout(t)
  }, [showing])
  const answer = (a: Al, allow: boolean) => {
    if (a.seq < 0) return void setView(allow && a.kind === 'ask' ? 'done' : 'main')
    const asks = a.kind === 'ask' || a.kind === 'pair'
    // 스스로 열린 판의 단추를 잘못 누르지 않게: 묻는 카드는 보인 뒤 0.5초 동안 허락을 안 받음
    if (asks && allow && Date.now() - (seen.current.get(a.seq) ?? 0) < 500) return
    invoke('notch_answer', { seq: a.seq, allow }).then(
      () => asks && setDone({ t: allow ? (a.kind === 'ask' ? '허락했어요' : '확인했어요') : '거절했어요', ok: allow }),
      (e) => setDone({ t: String(e), ok: false }), // 이미 답함 · 위험한 건 등 — 된 척하지 않음
    )
  }
  useEffect(() => {
    if (!done) return
    const t = setTimeout(() => setDone(null), 1400)
    return () => clearTimeout(t)
  }, [done])
  const flash = (id: string) => (setPulse(id), setTimeout(() => setPulse((p) => (p === id ? '' : p)), 700))
  // 기기 키: 이어져 있으면 연결 해제, 아니면 연결. 폰은 폰이 붙고 떼므로 이름만
  const toggleDev = (d: Dev) => {
    if (d.kind === 'phone' && !DEMO) return
    const on = !d.on
    if (DEMO) setDevs(devList.map((x) => (x.id === d.id ? { ...x, on } : x)))
    else void invoke('notch_dev', { id: d.id, on }).catch((e) => setCap((c) => (c ? { ...c, t: String(e) } : c)))
    if (on) flash(`d${d.id}`)
    setCap((c) => (c ? { ...c, t: `${d.name} ${on ? '연결 중' : '연결 해제'}` } : c))
  }
  // 넘어가기 = 커서만 다른 기기로 넘어감(link.cross). 연결(link.enabled)은 그대로 — 전엔 연결 켜기를 같이 써서 끄면 끊겼다(1.0.3).
  // store 에 비동기로 쓰이니 잠깐 뒤 Rust 가 다시 읽게
  const toggleCross = () => {
    setCross(!cross)
    if (isTauri) setTimeout(() => void linkApply(), 250)
    if (!cross) flash('x')
    setCap((c) => (c ? { ...c, t: `넘어가기 ${!cross ? '켜짐' : '꺼짐'}` } : c))
  }
  const settingsAt = (sec: string) => (isTauri ? void openSettings(sec) : undefined)
  // 화살표로 키 사이, Esc 로 닫기(앞 창으로 돌아감)
  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') return void (isTauri ? invoke('notch_close') : setOpen(false))
    const dir = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key]
    if (!dir) return
    const keys = [...(nc.current?.querySelectorAll<HTMLElement>('button') ?? [])]
    const i = keys.indexOf(document.activeElement as HTMLElement)
    keys[i < 0 ? (dir > 0 ? 0 : keys.length - 1) : (i + dir + keys.length) % keys.length]?.focus()
    e.preventDefault()
  }

  const devKey = (d: Dev) => (
    <button key={d.id} className={`k it dev${d.on ? ' on' : ''}${pulse === `d${d.id}` ? ' pulse' : ''}`} aria-pressed={d.on} aria-label={d.name}
      onClick={() => toggleDev(d)} {...hover(`${d.name} ${d.on ? '연결됨' : '꺼짐'}`)}>
      <Ic n={DEV_ICON[d.kind] ?? 'monitor'} />
      {SPARKS}
    </button>
  )
  const keys = [
    ...devs.map(devKey),
    <button key="add" className="k it add" aria-label="짝 맺기" onClick={() => settingsAt('link:devices')} {...hover('짝 맺기')}><Ic n="plus" /></button>,
  ]
  const crossKey = (
    <button key="cross" className={`k it${side ? '' : ' wide'}${cross ? ' on' : ''}${pulse === 'x' ? ' pulse flow' : ''}`} aria-pressed={cross}
      aria-label="넘어가기" onClick={toggleCross} {...hover(`넘어가기 ${cross ? '켜짐' : '꺼짐'}`)}>
      <Ic n="arrow-left-right" />
      {!side && <span className="mm" aria-hidden="true"><i /><i /><b /></span>}
      {SPARKS}
    </button>
  )
  const tools = [
    <button key="lay" className="k it" aria-label="화면 배치" onClick={() => settingsAt('link:layout')} {...hover('화면 배치')}><Ic n="layout-panel-left" /></button>,
    <button key="set" className="k it" aria-label="설정" onClick={() => setView('set')} {...hover('설정')}><Ic n="settings" /></button>,
  ]
  const main = side ? (
    <div className="ncol">{[...keys, crossKey, ...tools]}</div>
  ) : (
    <div>
      <div className="kr">{keys}</div>
      <div className="kr">{[crossKey, ...tools]}</div>
    </div>
  )
  const settings = (
    <div className="nset">
      <div className="nsh it">
        <button className="k sm" aria-label="뒤로" onClick={() => setView('main')}><Ic n="chevron-left" s /></button>
        <b>설정</b>
        <button className="more" onClick={() => settingsAt('general')}>모든 설정</button>
      </div>
      <div className="sl it">자리</div>
      <div className="it"><Seg label="자리" opts={[['top', '위'], ['left', '왼쪽'], ['right', '오른쪽']] as const} value={storedPlace} set={(v) => setPlace(v)} /></div>
      <div className="sl it">모니터</div>
      <div className="it"><MonPick mons={mons} choice={choice} set={setChoice} /></div>
      <div className="sl it">
        마우스 따라가기
        <button className="tg" role="switch" aria-checked={choice === 'mouse'} aria-label="마우스 있는 모니터 따라가기" onClick={() => setChoice(choice === 'mouse' ? '' : 'mouse')} />
      </div>
      <div className="sl it">머무는 시간</div>
      <div className="it"><Seg label="머무는 시간" opts={[[150, '짧게'], [250, '보통'], [500, '길게']] as const} value={dwell} set={setDwell} /></div>
      <div className="sl it">
        허락 알림
        <button className="tg" role="switch" aria-checked={askAlerts} aria-label="AI 허락 알림을 노치에 보이기" onClick={() => setAskAlerts(!askAlerts)} />
      </div>
    </div>
  )
  // 알림 한 줄: 앞 동그라미(상태 색) · 글 · 단추. 허락 · 짝 확인은 거절 / 허락, 받기는 열기 / 폴더
  const ICON: Record<string, [string, string]> = {
    recv: ['file', 'ok'], copy: ['clipboard', 'ok'], conn: ['link', 'ok'], drop: ['triangle-alert', 'fail'], sent: ['check', 'ok'], fail: ['triangle-alert', 'fail'],
    ask: ['shield', 'ask'], pair: ['link', 'ask'], talk: ['check', 'ok'],
  }
  const card = (a: Al) => {
    const [ic, tone] = ICON[a.kind] ?? ['check', 'ok']
    const ask = a.kind === 'ask' || a.kind === 'pair'
    return (
      <div className="ar" key={a.seq} title={`${a.title}${a.sub ? ` · ${a.sub}` : ''}`}>
        <span className={`ic ${tone}`}><Ic n={ic} s /></span>
        <span className="tx1">{a.kind === 'ask' ? <code>{a.title}</code> : a.title}{(a.danger ? 'ARA 창에서 허락해요' : a.sub) && <> <em>{a.danger ? 'ARA 창에서 허락해요' : a.sub}</em></>}</span>
        {a.kind === 'recv' && (a.key || a.seq < 0) && (
          <>
            <button className="k sm" aria-label="열기" onClick={() => (a.seq >= 0 && void (RISKY.test(a.key) ? shelfFolder() : openPath(a.key)), answer(a, true))}><Ic n="external-link" s /></button>
            <button className="k sm" aria-label="폴더 열기" onClick={() => (a.seq >= 0 && void shelfFolder(), answer(a, true))}><Ic n="folder" s /></button>
          </>
        )}
        {ask && (
          <>
            <button className="k sm" aria-label="거절" onClick={() => answer(a, false)}><Ic n="x" s /></button>
            {/* 위험한 건(길거나 ARA 가 위험 표시)은 글 전체가 보이는 ARA 창에서만 허락 — 노치는 거절만 */}
            {!a.danger && <button className="k sm pri" aria-label={a.kind === 'ask' ? '허락' : '숫자가 같아요'} onClick={() => answer(a, true)}><Ic n="check" s /></button>}
          </>
        )}
      </div>
    )
  }
  const doneCard = ({ t, ok }: { t: string; ok: boolean }) => (
    <div className="ar">
      <span className={`ic ${ok ? 'ok' : 'fail'} ck`}><Ic n={ok ? 'check' : 'x'} s /></span>
      <span className="tx1">{t}</span>
    </div>
  )
  const mini = (list: Al[]) => (
    <div className="mini" role="button" tabIndex={0} aria-label={`답할 알림 ${list.length}개 — 펼치기`} onPointerEnter={() => setExpand(true)} onFocus={() => setExpand(true)}>
      <Ic n={list[0].kind === 'pair' ? 'link' : 'shield'} s />
      <span className="nmono">{list.length}</span>
    </div>
  )
  // 보일 알림: 잠깐 알림 하나 → 없으면 묻는 알림(6초 보인 뒤 "허락 N", 커서를 올리면 펼침).
  // 사용자가 닫아 접힌(Rust folded) 묻는 알림은 판을 차지하지 않고 평소 판 위에 "허락 N" 한 줄로
  const shownLong = (a: Al) => seen.current.has(a.seq) && Date.now() - seen.current.get(a.seq)! >= FOLD_MS
  const parked = sticky.length > 0 && sticky[0].folded && !expand
  let alertView: JSX.Element | null = null
  if (done) alertView = doneCard(done)
  else if (transient) alertView = card(transient)
  else if (sticky.length && !parked) alertView = shownLong(sticky[0]) && !expand ? mini(sticky) : card(sticky[0])
  else if (view === 'done') alertView = doneCard({ t: '허락했어요', ok: true })
  else if (view === 'mini') alertView = mini([DEMO_AL.mini])
  else if (DEMO_AL[view]) alertView = card(DEMO_AL[view])
  const content = alertView ?? (view === 'set' ? <div className="npad">{settings}</div> : <div className="npad">{parked && mini(sticky)}{main}</div>)
  return (
    <div className={`nw ${place}${side ? ' side' : ''}${solid ? ' solid' : ''}${isTauri ? '' : ' mock'}`} onKeyDown={onKey} onPointerLeave={() => setExpand(false)}>
      <div className={open ? 'notch' : 'notch out'} ref={body} role="region" aria-label="헤라 노치" {...(open ? {} : { inert: '' })}>
        <div className="clip">
          <div className={enter ? 'nc enter' : 'nc'} ref={nc}>{content}</div>
        </div>
      </div>
      {/* 이름 꼬리표: 머물 때만 판 밖에 뜸 — 위 자리는 판 8px 아래 가운데, 옆 자리는 그 키 옆 (판 높이는 키에 맞춤) */}
      <div ref={capEl} className={open && cap && view === 'main' && !alertView ? 'capx on' : 'capx'} aria-hidden="true"
        style={{ top: !cap ? 0 : side ? cap.y + 10 : (solid ? 0 : GAP) + (nc.current?.offsetHeight ?? 0) + 8 }}>
        {oldCap && <span key={`o${oldCap}`} className="old">{oldCap}</span>}
        {cap && <span key={cap.t} className="new">{cap.t}</span>}
      </div>
    </div>
  )
}
