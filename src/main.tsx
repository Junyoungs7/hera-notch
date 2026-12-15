import { createRoot } from 'react-dom/client'
import './styles/win.css'
import './styles/kept.css'
import { closeSelf } from './data/api'
import { SettingsWin } from './win/Settings'
import { DragLayer } from './win/Drag'
import { NotchWin } from './win/Notch'
import { Fx, type FxKind } from './surfaces/Fx'

/* 창 1개 = 표면 1개 (?surface=). drag(받침·포탈) · notch(노치) · settings · fx(화면 효과) */
const q = new URLSearchParams(location.search)
const surface = q.get('surface') ?? 'settings'
const dark = matchMedia('(prefers-color-scheme: dark)')
const theme = () => (document.documentElement.dataset.theme = dark.matches ? 'dark' : 'light')
theme()
dark.addEventListener('change', theme)

function App() {
  if (surface === 'drag') return <DragLayer />
  if (surface === 'notch') return <NotchWin />
  if (surface === 'fx') return <Fx kind={(q.get('fx') as FxKind) ?? 'snow'} onDone={() => void closeSelf()} />
  return <SettingsWin sec={q.get('sec')} />
}

createRoot(document.getElementById('root')!).render(<App />)
