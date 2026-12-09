import { useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react'

export type Mood = 'happy' | 'resting' | 'puzzled' | 'sorry'

type Art = readonly [string, string]
type Eyes = { art: Art; animation: string }
type Life = { head: string; ball?: string; seams?: string; eyes: readonly Eyes[] }

const art = (name: string): Art => [`/images/mascot/pup-${name}-128.webp`, `/images/mascot/pup-${name}-256.webp`]

const PORTRAIT: Record<Mood, Art> = {
  happy: art('happy'),
  resting: art('resting'),
  puzzled: art('puzzled'),
  sorry: art('sorry'),
}

const LIFE: Record<Mood, Life> = {
  happy: {
    head: 'pup-anim-hop',
    ball: 'pup-anim-toss',
    seams: 'pup-anim-toss-spin',
    eyes: [
      { art: art('happy-look'), animation: 'pup-anim-look' },
      { art: art('happy-blink-half'), animation: 'pup-anim-happy-blink-half' },
      { art: art('happy-blink'), animation: 'pup-anim-happy-blink' },
    ],
  },
  resting: {
    head: 'pup-anim-resting-breath',
    ball: 'pup-anim-resting-ball',
    seams: 'pup-anim-resting-seams',
    eyes: [
      { art: art('resting-peek-half'), animation: 'pup-anim-resting-peek-half' },
      { art: art('resting-peek'), animation: 'pup-anim-resting-peek' },
    ],
  },
  puzzled: {
    head: 'pup-anim-tilt',
    ball: 'pup-anim-puzzled-ball',
    seams: 'pup-anim-puzzled-seams',
    eyes: [
      { art: art('puzzled-blink-half'), animation: 'pup-anim-puzzled-blink-half' },
      { art: art('puzzled-blink'), animation: 'pup-anim-puzzled-blink' },
    ],
  },
  sorry: {
    head: 'pup-anim-sorry-head',
    eyes: [
      { art: art('sorry-blink-half'), animation: 'pup-anim-sorry-blink-half' },
      { art: art('sorry-blink'), animation: 'pup-anim-sorry-blink' },
    ],
  },
}

const PEEK_EYES = ['pup-corner-look', 'pup-corner-blink-half', 'pup-corner-blink'] as const

const srcsetOf = ([small, large]: Art): string => `${small} 128w, ${large} 256w`

let activeFigures = 0
const pagePupListeners = new Set<() => void>()

function emitPagePupChange() {
  for (const listener of pagePupListeners) listener()
}

function subscribePagePup(listener: () => void) {
  pagePupListeners.add(listener)
  return () => {
    pagePupListeners.delete(listener)
  }
}

function getPagePupSnapshot() {
  return activeFigures > 0
}

export function KuroPup({ mood, width, className }: { mood: Mood; width: number; className?: string }) {
  useLayoutEffect(() => {
    const root = document.documentElement
    const wasEmpty = activeFigures === 0
    activeFigures += 1
    root.dataset.pagePup = ''
    if (wasEmpty) emitPagePupChange()
    return () => {
      activeFigures -= 1
      if (activeFigures === 0) {
        delete root.dataset.pagePup
        emitPagePupChange()
      }
    }
  }, [])

  return <KuroFigure key={mood} mood={mood} width={width} className={className} />
}

function KuroFigure({ mood, width, className }: { mood: Mood; width: number; className?: string }) {
  const [loaded, setLoaded] = useState(false)
  const [started, setStarted] = useState(false)
  const life = LIFE[mood]
  const portrait = PORTRAIT[mood]

  useEffect(() => {
    if (started || !loaded) return
    const start = () => {
      if (document.visibilityState === 'visible') setStarted(true)
    }
    start()
    document.addEventListener('visibilitychange', start)
    return () => document.removeEventListener('visibilitychange', start)
  }, [started, loaded])

  const rootClass = `pup ${loaded ? 'pup-visible' : 'pup-hidden'} ${className ?? ''}`.trim()
  return (
    <span data-pup="" aria-hidden="true" style={{ width, height: width }} className={rootClass}>
      <span className={`pup-layer ${started ? life.head : ''}`.trim()}>
        <img
          src={portrait[0]}
          srcSet={srcsetOf(portrait)}
          sizes={`${width}px`}
          alt=""
          width={256}
          height={256}
          draggable={false}
          decoding="async"
          ref={(img) => {
            if (img?.complete && img.naturalWidth > 0) setLoaded(true)
          }}
          onLoad={() => setLoaded(true)}
          onError={() => setLoaded(false)}
          className="pup-img"
        />
        {life.eyes.map((eyes) => (
          <EyeFrame
            key={eyes.art[0]}
            artPair={eyes.art}
            width={width}
            animation={started ? eyes.animation : undefined}
          />
        ))}
      </span>
      {life.ball && (
        <span className={`pup-ball ${mood === 'puzzled' ? 'pup-ball-left' : ''} ${started ? life.ball : ''}`.trim()}>
          <TennisBall seams={started ? life.seams : undefined} />
        </span>
      )}
    </span>
  )
}

export function KuroSidebarPeek() {
  const [ready, setReady] = useState(false)
  const pagePupActive = useSyncExternalStore(subscribePagePup, getPagePupSnapshot, getPagePupSnapshot)
  const headRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const imgs = [...(headRef.current?.querySelectorAll('img') ?? [])]
    if (imgs.length === 0) return
    let cancelled = false
    void Promise.all(imgs.map((img) => img.decode().catch(() => undefined))).then(() => {
      if (!cancelled) setReady(true)
    })
    return () => {
      cancelled = true
    }
  }, [])

  const showPeek = ready && !pagePupActive

  return (
    <div className="sidebar-pup-stage" aria-hidden="true">
      <div className="sidebar-pup" data-pup="" data-up={showPeek ? '' : undefined}>
        <div ref={headRef} className="sidebar-pup-head">
          <img
            src={PORTRAIT.happy[0]}
            srcSet={srcsetOf(PORTRAIT.happy)}
            sizes="92px"
            alt=""
            width={256}
            height={256}
            draggable={false}
            decoding="async"
            className="pup-img"
          />
          {LIFE.happy.eyes.map((eye, i) => (
            <img
              key={eye.art[0]}
              src={eye.art[0]}
              srcSet={srcsetOf(eye.art)}
              sizes="92px"
              alt=""
              width={256}
              height={256}
              draggable={false}
              decoding="async"
              className={`pup-img pup-eyes ${PEEK_EYES[i]}`}
            />
          ))}
        </div>
      </div>
    </div>
  )
}

function EyeFrame({
  artPair,
  width,
  animation,
}: {
  artPair: Art
  width: number
  animation: string | undefined
}) {
  const [loaded, setLoaded] = useState(false)
  return (
    <img
      src={artPair[0]}
      srcSet={srcsetOf(artPair)}
      sizes={`${width}px`}
      alt=""
      width={256}
      height={256}
      draggable={false}
      decoding="async"
      ref={(img) => {
        if (img?.complete && img.naturalWidth > 0) setLoaded(true)
      }}
      onLoad={() => setLoaded(true)}
      className={`pup-img pup-eyes ${!loaded ? 'pup-eye-unloaded' : ''} ${animation ?? ''}`.trim()}
    />
  )
}

function TennisBall({ seams }: { seams: string | undefined }) {
  const shading = useId()
  const felt = `${shading}-felt`
  return (
    <>
      <svg viewBox="0 0 20 20" className="pup-ball-svg" focusable="false">
        <defs>
          <filter id={felt} x="0" y="0" width="100%" height="100%">
            <feTurbulence type="fractalNoise" baseFrequency="0.85" numOctaves="2" stitchTiles="stitch" />
            <feColorMatrix type="saturate" values="0" />
            <feComponentTransfer>
              <feFuncA type="linear" slope="0.18" />
            </feComponentTransfer>
            <feComposite in2="SourceGraphic" operator="in" />
            <feBlend in="SourceGraphic" mode="soft-light" />
          </filter>
          <radialGradient id={shading} cx="0.36" cy="0.32" r="0.75">
            <stop offset="0" className="pup-ball-highlight" />
            <stop offset="0.55" className="pup-ball-mid" />
            <stop offset="1" className="pup-ball-shade" />
          </radialGradient>
        </defs>
        <circle cx="10" cy="10" r="9" fill={`url(#${shading})`} filter={`url(#${felt})`} />
      </svg>
      <span className={`pup-layer ${seams ?? ''}`.trim()}>
        <svg viewBox="0 0 20 20" className="pup-ball-svg" focusable="false">
          <path d="M4.2 4.8c3.6 2.6 3.6 7.8 0 10.4" fill="none" className="pup-seam" />
          <path d="M15.8 4.8c-3.6 2.6-3.6 7.8 0 10.4" fill="none" className="pup-seam" />
        </svg>
      </span>
    </>
  )
}
