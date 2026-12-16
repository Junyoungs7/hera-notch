import { useEffect, useState, type ReactNode } from 'react'
import { getVersion } from '@tauri-apps/api/app'
import { invoke } from '@tauri-apps/api/core'
import { appDataDir } from '@tauri-apps/api/path'
import { autostart, isTauri, onEvent, openFx, openPath, useValue, type LinkCfg } from '../data/api'
import { KeyRows, MAC_LABEL, MonitorCanvas, PRESETS, WIN_LABEL, mapped } from '../surfaces/LinkExtras'
import { pickFx, type Weather } from '../surfaces/Fx'
import { Ico, type IcoKey } from './icons'
import { LINK_DEFAULT, linkLook, useLink, useShare, type Link } from './link'
import { peopleConfirm, peopleForget, peopleMyIp, peoplePair, peoplePairIp, usePeople } from './people'

/* 설정 창 (보통 Windows 창, 처음 열 때 만들고 닫으면 파괴). 섹션 4개 — 모든 항목은 진짜 store 키·Rust 명령에 이어져 있다 (docs/spec.md). */
type Sec = 'general' | 'link' | 'deco' | 'about'
const SECS: [Sec, string, IcoKey][] = [['general', '일반', 'home'], ['link', '연결', 'link'], ['deco', '꾸미기', 'spark'], ['about', '정보', 'info']]
type LinkTab = 'devices' | 'layout' | 'keyboard' | 'adv'
const LTABS: [LinkTab, string][] = [['devices', '기기'], ['layout', '화면 배치'], ['keyboard', '키보드'], ['adv', '고급']]
export const parseSec = (s: string | null): [Sec, LinkTab] => {
  const [a, b] = (s ?? 'general').split(':')
  return [(SECS.some(([k]) => k === a) ? a : 'general') as Sec, (LTABS.some(([k]) => k === b) ? b : 'devices') as LinkTab]
}

const Row = ({ t, s, children }: { t: ReactNode; s?: ReactNode; children?: ReactNode }) => (
  <div className="row"><span className="tt"><b>{t}</b>{s && <small>{s}</small>}</span>{children}</div>
)
export const Sw = ({ on, set, label }: { on: boolean; set: (v: boolean) => void; label: string }) => (
  <button className="sw" role="switch" aria-checked={on} aria-label={label} onClick={() => set(!on)} />
)

export function SettingsWin({ sec: sec0 }: { sec: string | null }) {
  const [[sec, ltab], setNav] = useState(() => parseSec(sec0))
  const [msg, setMsg] = useState<{ t: string; n: number } | null>(null)
  const say = (t: string) => setMsg((x) => ({ t, n: (x?.n ?? 0) + 1 }))
  useEffect(() => {
    if (!msg) return
    const h = setTimeout(() => setMsg(null), 2000)
    return () => clearTimeout(h)
  }, [msg?.n])
  // 이미 열린 창에 다른 섹션 요청 (노치 '설정' 등)
  useEffect(() => (isTauri ? onEvent<string>('settings-sec', (s) => setNav(parseSec(s))) : undefined), [])
  const link = useLink()
  const look = linkLook(link)
  return (
    <div className="set">
      <nav aria-label="설정 섹션">
        {SECS.map(([k, l, ic]) => (
          <button key={k} data-sec={k} aria-current={sec === k ? 'page' : 'false'} onClick={() => setNav([k, ltab])}>
            <Ico k={ic} />{l}{k === 'link' && <i className="dot" data-st={look.st} />}
          </button>
        ))}
      </nav>
      <main data-pane={sec}>
        {sec === 'general' && <General say={say} />}
        {sec === 'link' && <LinkPane b={link} tab={ltab} setTab={(t) => setNav(['link', t])} say={say} />}
        {sec === 'deco' && <Deco say={say} />}
        {sec === 'about' && <About say={say} />}
      </main>
      {msg && <div key={msg.n} className="say" role="status">{msg.t}</div>}
    </div>
  )
}

/* ── 일반 ── */
function General({ say }: { say: (t: string) => void }) {
  const [auto, setAuto] = useState(false)
  useEffect(() => void (isTauri && autostart().then(setAuto, () => {})), [])
  const [getShare, setShare] = useShare()
  const [ripple, setRipple] = useValue('ripple.enabled', true)
  const [locator, setLocator] = useValue('locator.enabled', true)
  const [tap, setTap] = useValue('link.tap', true)
  const [people, setPeople] = useValue('people.enabled', true)
  const [name, setName] = useValue('people.name', '')
  const [draft, setDraft] = useState(name)
  useEffect(() => setDraft(name), [name])
  const folder = () => void appDataDir().then((d) => openPath(d)).then(() => say('탐색기에서 열었어요'), (e) => say(String(e)))
  return (
    <>
      <h1>일반</h1>
      <Row t="Windows 시작 시 Hera 실행" s="로그인하면 알림 영역에 조용히 시작해요"><Sw on={auto} label="Windows 시작 시 실행" set={(v) => (isTauri ? void autostart(v).then(setAuto) : setAuto(v))} /></Row>
      <h2>노치</h2>
      <NotchPlace />
      <h2>기능</h2>
      <Row t="클립보드 공유" s="연결된 PC(맥 · Windows)와 복사·붙여넣기를 함께 써요 (텍스트)"><Sw on={getShare('clip')} set={(v) => setShare('clip', v)} label="클립보드 공유" /></Row>
      <Row t="두 번 톡톡 쳐야 넘어가기" s="화면 끝에 닿았다가 0.4초 안에 한 번 더 밀면 넘어가요 · 실수로 넘어가는 걸 막아요"><Sw on={tap} set={setTap} label="두 번 톡톡 쳐야 넘어가기" /></Row>
      <Row t="넘어갈 때 물결" s="마우스가 다른 PC로 넘어가고 돌아올 때 화면 끝에 물결"><Sw on={ripple} set={setRipple} label="넘어갈 때 물결" /></Row>
      <Row t="흔들어 커서 찾기" s="마우스를 좌우로 빠르게 흔들면 커서 둘레에 물결"><Sw on={locator} set={setLocator} label="흔들어 커서 찾기" /></Row>
      <h2>사람에게 보내기</h2>
      <Row t="같은 네트워크의 Hera와 파일 주고받기" s="등록한 사람끼리만 주고받아요 · 끄면 근처 사람 목록에 내 이름이 보이지 않아요"><Sw on={people} set={setPeople} label="사람에게 보내기" /></Row>
      <Row t="내 이름" s="다른 사람 Hera에 보이는 이름 · 비워 두면 Windows 사용자 이름">
        <input className="inp" data-people-name value={draft} placeholder="Windows 사용자 이름" maxLength={40} style={{ width: 160 }} aria-label="내 이름"
          onChange={(e) => setDraft(e.target.value)} onBlur={() => draft.trim() !== name && setName(draft.trim())} onKeyDown={(e) => e.key === 'Enter' && draft.trim() !== name && setName(draft.trim())} />
      </Row>
      {people && <PeopleList />}
      <h2>데이터</h2>
      <Row t="설정 폴더" s={<span className="mono">%APPDATA%\dev.hera.dock</span>}><button className="btn" onClick={folder} disabled={!isTauri}><Ico k="folder" />열기</button></Row>
    </>
  )
}

/* ── 노치 자리 (1.0.4) — 노치 안 설정과 같은 키(notch.place · notch.monitor)라 어느 쪽에서 바꿔도 같이 바뀐다 ── */
type NMon = [string, [number, number, number, number], number, boolean]
const MOCK_NMONS: NMon[] = [['DISPLAY1', [0, 0, 2560, 1440], 1.5, true], ['DISPLAY2', [2560, 180, 1920, 1080], 1, false]]
const PLACES = [['top', '위'], ['left', '왼쪽'], ['right', '오른쪽']] as const
function NotchPlace() {
  const [place, setPlace] = useValue<string>('notch.place', 'top')
  const [choice, setChoice] = useValue('notch.monitor', '')
  const [mons, setMons] = useState<NMon[]>(isTauri ? [] : MOCK_NMONS)
  useEffect(() => void (isTauri && invoke<NMon[]>('notch_monitors').then(setMons, () => {})), [])
  const follow = choice === 'mouse'
  const known = mons.some((m) => m[0] === choice) // 고른 모니터가 빠졌으면 Rust 처럼 주 모니터
  const on = (m: NMon) => choice === m[0] || (!known && m[3])
  const name = (m: NMon, i: number) => `${i + 1}${m[3] ? ' · 주 모니터' : ''}`
  const [x0, y0] = [Math.min(...mons.map((m) => m[1][0])), Math.min(...mons.map((m) => m[1][1]))]
  const [x1, y1] = [Math.max(...mons.map((m) => m[1][0] + m[1][2])), Math.max(...mons.map((m) => m[1][1] + m[1][3]))]
  const k = mons.length ? Math.min(360 / (x1 - x0), 120 / (y1 - y0)) : 1 // 설정 창(720) 본문 폭 안
  const at = mons.findIndex(on)
  const label = PLACES.find((p) => p[0] === place)?.[1] ?? '위'
  return (
    <>
      <div className="row nplace">
        <span className="tt"><b>노치 자리</b><small>모니터와 자리를 눌러 골라요 · 노치의 설정에서 바꿔도 같이 바뀌어요</small></span>
        <div className={`nmap${follow ? ' follow' : ''}`} role="radiogroup" aria-label="노치 자리">
          <div className="nbox" style={{ width: (x1 - x0) * k, height: (y1 - y0) * k }}>
            {mons.map((m, i) => (
              <div key={m[0]} className="nm" data-on={!follow && on(m)} onClick={() => setChoice(m[0])}
                style={{ left: (m[1][0] - x0) * k + 3, top: (m[1][1] - y0) * k, width: m[1][2] * k - 6, height: m[1][3] * k }}>
                <span className="nmt">{name(m, i)}<small>{m[1][2]}×{m[1][3]}</small></span>
                {PLACES.map(([p, l]) => (
                  <button key={p} className={`spot ${p}`} role="radio" aria-checked={(follow || on(m)) && place === p} aria-label={`모니터 ${name(m, i)} ${l}`}
                    onClick={(e) => (e.stopPropagation(), setPlace(p), follow || setChoice(m[0]))} />
                ))}
              </div>
            ))}
          </div>
        </div>
        <small className="nsum" role="status">{follow ? '마우스가 있는 모니터' : `모니터 ${at < 0 ? 1 : name(mons[at], at)}`} · {label}</small>
      </div>
      <Row t="마우스 있는 모니터 따라가기" s="켜면 마우스가 있는 모니터에 노치가 떠요 · 자리는 위에서 고른 대로"><Sw on={follow} set={(v) => setChoice(v ? 'mouse' : '')} label="마우스 있는 모니터 따라가기" /></Row>
    </>
  )
}

/* ── 보낼 사람 (W4: 트레이 패널에서 옮김) — 등록한 사람 · 지우기 · 근처 · IP 로 추가 · 숫자 확인(노치 알림과 같은 답) ── */
function PeopleList() {
  const { people, near, pair, online } = usePeople()
  const [adding, setAdding] = useState(false)
  const [ip, setIp] = useState('')
  const [ipErr, setIpErr] = useState('')
  const [myIp, setMyIp] = useState<string | null>(null)
  useEffect(() => void (adding && isTauri && peopleMyIp().then(setMyIp, () => {})), [adding])
  const byIp = () => ip.trim() && (setIpErr(''), void peoplePairIp(ip.trim()).then(() => setIp(''), (e) => setIpErr(String(e))))
  const fresh = near.filter((n) => !n.known)
  return (
    <>
      {people.map((p) => (
        <Row key={p.id} t={p.name} s={online(p.id) ? '켜져 있어요' : '꺼져 있거나 근처에 없어요'}>
          <button className="btn" data-people-del={p.id} onClick={() => void peopleForget(p.id)} aria-label={`${p.name} 등록 지우기`}>지우기</button>
        </Row>
      ))}
      {pair && (
        <Row t={<span className="mono">{pair.code}</span>} s={`${pair.name} 화면의 숫자와 같나요?`}>
          <button className="btn" onClick={() => void peopleConfirm(false)}>아니요</button>
          <button className="btn pri" onClick={() => (void peopleConfirm(true), setAdding(false))}>같아요</button>
        </Row>
      )}
      <Row t="사람 추가" s={people.length ? undefined : '같은 네트워크의 Hera를 추가하면 파일을 바로 보낼 수 있어요'}>
        <button className="btn" data-people-add aria-expanded={adding} onClick={() => setAdding(!adding)}>{adding ? '닫기' : '추가'}</button>
      </Row>
      {adding && !pair && (
        <>
          {fresh.map((n) => (
            <Row key={n.pk} t={n.name} s="근처의 Hera"><button className="btn pri" data-near-pk={n.pk} onClick={() => void peoplePair(n.pk).catch(() => {})}>등록</button></Row>
          ))}
          <Row t="IP로 추가" s={ipErr || (myIp ? `내 IP ${myIp} — 상대가 이 주소로 추가할 수 있어요` : fresh.length ? undefined : '근처에 자동으로 보이는 Hera가 없어요')}>
            <input className="inp mono" data-ip value={ip} placeholder="192.168.0.12" aria-label="상대 IP 주소" spellCheck={false} style={{ width: 140 }}
              onChange={(e) => (setIp(e.target.value), setIpErr(''))} onKeyDown={(e) => e.key === 'Enter' && byIp()} />
            <button className="btn" data-ip-go disabled={!ip.trim()} onClick={byIp}>추가</button>
          </Row>
        </>
      )}
    </>
  )
}

/* ── 연결 ── */
function LinkPane({ b, tab, setTab, say }: { b: Link; tab: LinkTab; setTab: (t: LinkTab) => void; say: (t: string) => void }) {
  const c: LinkCfg = { ...LINK_DEFAULT, ...b.cfg }
  const put = (patch: Partial<LinkCfg>) => b.setCfg({ ...c, ...patch })
  const look = linkLook(b)
  const m = mapped(c)
  const field = (key: 'me' | 'filePort', label: string, width: number, num = false) => (
    <input className={`inp ${num ? 'mono' : ''}`} key={String(c[key])} defaultValue={c[key]} style={{ width }} aria-label={label}
      onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
      onBlur={(e) => {
        const v = e.target.value.trim()
        if (!v || v === String(c[key])) return
        if (num) Number(v) > 0 && put({ [key]: Number(v) })
        else put({ [key]: v })
      }} />
  )
  const sub = c.role === 'sub'
  return (
    <>
      <h1>연결</h1>
      <Row t={look.title} s={look.sub}><Sw on={b.on} set={b.setOn} label="연결" /></Row>
      {b.pair && (
        <div className="pair" data-code={b.pair.code}>
          <span className="code">{b.pair.code.slice(0, 3)} {b.pair.code.slice(3)}<small>{b.pair.name} 화면에도 같은 숫자가 떠 있나요?</small></span>
          <button className="btn" data-pair="no" onClick={() => b.onPair(false)}>아니요</button>
          <button className="btn pri" data-pair="ok" onClick={() => b.onPair(true)}>같아요</button>
        </div>
      )}
      <div className="tabs" role="tablist">
        {LTABS.map(([k, l]) => <button key={k} role="tab" data-ltab={k} aria-selected={tab === k} onClick={() => setTab(k)}>{l}</button>)}
      </div>
      {tab === 'devices' && (
        <>
          <Row t="이 PC 이름" s="다른 기기 Hera에 이 이름으로 보여요">{field('me', '이 PC 이름', 160)}</Row>
          <h2>이 PC의 역할</h2>
          <div className="presets role" role="radiogroup" aria-label="이 PC의 역할">
            <button role="radio" aria-checked={!sub} data-role="main" onClick={() => put({ role: 'main' })}><b>중심</b><small>이 PC 마우스·키보드로 맥과 다른 Windows를 움직여요</small></button>
            <button role="radio" aria-checked={sub} data-role="sub" onClick={() => put({ role: 'sub' })}><b>받는 쪽</b><small>다른 PC(중심)의 마우스·키보드가 이 PC를 움직여요</small></button>
          </div>
          {sub ? (
            <>
              <Row t="중심 PC 주소" s="비워 두면 같은 네트워크에서 자동으로 찾아요 · 못 찾으면 중심 PC의 IP를 적어 주세요">
                <input className="inp mono" data-server key={c.server} defaultValue={c.server} placeholder="자동" style={{ width: 160 }} aria-label="중심 PC 주소"
                  onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} onBlur={(e) => e.target.value.trim() !== c.server && put({ server: e.target.value.trim() })} />
              </Row>
              {b.serverName && <Row t={b.serverName} s={b.status?.state === 'connected' ? '이 PC를 움직이는 중' : '짝을 맞춘 중심 PC'}><button className="btn danger" data-unpair onClick={() => (b.onUnpair(), say('중심 PC와의 짝을 풀었어요'))}>짝 풀기</button></Row>}
            </>
          ) : (
            <>
              <h2>이어진 기기</h2>
              {b.devs.map((d) => (
                <Row key={d.id} t={d.name} s={`${d.os === 'mac' ? '맥' : 'Windows'} · ${d.files ? '연결됨' : d.paired ? '꺼져 있음' : '아직 짝을 맞추지 않았어요'}`}>
                  <button className="btn danger" data-dev-del={d.id} title={d.paired ? '이 기기 빼기' : '맥을 쓰지 않으면 빼 두세요'} onClick={() => (b.onUnpair(d.id), say(`${d.name}을(를) 뺐어요`))}>빼기</button>
                </Row>
              ))}
              <p className="note-line">기기를 더하려면: 맥은 맥 Hera에서 이 PC를 고르고, 다른 Windows는 그 PC의 Hera 설정 › 연결에서 <b>받는 쪽</b>을 고르세요. 이 PC에 숫자 확인이 떠요.</p>
            </>
          )}
        </>
      )}
      {tab === 'layout' && (
        <>
          <MonitorCanvas connected={!!b.filesPeer} />
        </>
      )}
      {tab === 'keyboard' && (
        <>
          <h2>{look.peer}에서 쓸 때 수식키</h2>
          <div className="presets" role="radiogroup">
            {PRESETS.map(([k, t, s]) => <button key={k} role="radio" aria-checked={c.keymap === k} data-keymap={k} onClick={() => put({ keymap: k })}><b>{t}</b><small>{s}</small></button>)}
          </div>
          <div className="kbrow">
            {(['ctrl', 'super', 'alt', 'space', 'altgr', 'ctrl'] as const).map((k, i) => k === 'space'
              ? <span key={i} className="wide"><small>Space</small></span>
              : <span key={i} className={m[k] !== k ? 'chg' : ''}><b>{WIN_LABEL[k]}</b><small>{MAC_LABEL[m[k]]}</small></span>)}
          </div>
          {c.keymap === 'custom' && <KeyRows c={c} put={put} />}
          <p className="note-line">한/영 키를 누르면 맥 Hera가 입력 소스를 바꿔요.</p>
        </>
      )}
      {tab === 'adv' && (
        <>
          <Row t="연결된 PC 위치" s="이 PC 화면 기준 · 모니터마다 정하려면 화면 배치">
            <select value={c.side} aria-label="연결된 PC 위치" onChange={(e) => put({ side: e.target.value as LinkCfg['side'] })}>
              {[['right', '오른쪽'], ['left', '왼쪽'], ['top', '위'], ['bottom', '아래']].map(([v, l]) => <option key={v} value={v}>{l}</option>)}
            </select>
          </Row>
          <Row t="연결 포트" s="입력·클립보드·파일이 모두 이 암호 채널로 (짝을 맞춘 기기만)">{field('filePort', '연결 포트', 90, true)}</Row>
        </>
      )}
    </>
  )
}

/* ── 꾸미기 ── */
function Deco({ say }: { say: (t: string) => void }) {
  const [on, setOn] = useValue('deco.enabled', false)
  const [city, setCity] = useValue('fx.city', '서울')
  const [weather] = useValue<Weather | null>('fx.weather', null)
  const [draft, setDraft] = useState(city)
  useEffect(() => setDraft(city), [city])
  const save = () => draft.trim() && draft.trim() !== city && setCity(draft.trim())
  return (
    <>
      <h1>꾸미기</h1>
      <h2>날씨·계절 효과</h2>
      <Row t="꾸미기" s="눈·비·노을·달 같은 효과를 바탕화면에 잠깐 띄워요"><Sw on={on} set={setOn} label="꾸미기" /></Row>
      {!on && <p className="note-line">꺼져 있어요 — 켜면 아래 설정대로 움직여요.</p>}
      <Row t="도시" s={`${city} · ${weather ? `${weather.text} ${weather.temp}°` : '날씨 정보 없음'} · 눈·비가 오기 시작할 때, 노을, 달이 뜰 때 잠깐 보여요`}>
        <input className="inp" value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={save} onKeyDown={(e) => e.key === 'Enter' && save()} style={{ width: 140 }} aria-label="도시" />
      </Row>
      <Row t="지금 한 번 보기" s="지금 날씨·시간대에 맞는 효과를 띄워요"><button className="btn" onClick={() => (void openFx(pickFx(new Date(), weather)), say('바탕화면에 효과를 띄웠어요'))}><Ico k="play" />보기</button></Row>
    </>
  )
}

/* ── 정보 ── */
function About({ say }: { say: (t: string) => void }) {
  const [v, setV] = useState('0.1.0')
  const [busy, setBusy] = useState(false)
  useEffect(() => void (isTauri && getVersion().then(setV, () => {})), [])
  const check = () => (setBusy(true), void invoke<string>('update_check').then(say, (e) => say(String(e))).finally(() => setBusy(false)))
  return (
    <>
      <h1>정보</h1>
      <Row t={`Hera ${v}`} s="여러 PC를 하나처럼 — 연결 · 클립보드 · 파일">
        <button className="btn" data-update disabled={!isTauri || busy} onClick={check}>{busy ? '확인하는 중…' : '업데이트 확인'}</button>
      </Row>
      <Row t="자동 업데이트" s="켜져 있는 동안 3시간마다 새 판을 확인해 조용히 설치하고 다시 켜져요" />
      <Row t="오픈 소스 라이선스" s="Tauri (MIT/Apache-2.0)" />
      <Row t="개인정보" s="파일·글은 연결하거나 등록한 PC 사이에서만 오가요. 서버로 보내거나 사용 기록을 모으지 않아요" />
    </>
  )
}
