import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import '@greglum/shelfwake/shelfwake.css'
import './styles/tokens.css'
import './styles/shell.css'
import './styles/week-grid.css'
import './styles/controls.css'
import './styles/views.css'
import './styles/mascot.css'
import App from './App'

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
)
