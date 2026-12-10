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

let activeStack: string[] = []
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

function getTopPagePup(): string | null {
  return activeStack.length > 0 ? activeStack[activeStack.length - 1] : null
}

function getPagePupActive(): boolean {
  return activeStack.length > 0
}

function acquirePagePup(id: string) {
  if (activeStack.includes(id)) return
  activeStack = [...activeStack, id]
  document.documentElement.dataset.pagePup = ''
  emitPagePupChange()
}

function releasePagePup(id: string) {
  if (!activeStack.includes(id)) return
  activeStack = activeStack.filter((entry) => entry !== id)
  if (activeStack.length === 0) {
    delete document.documentElement.dataset.pagePup
  }
  emitPagePupChange()
}

export function KuroPup({ mood, width }: { mood: Mood; width: number }) {
  return <KuroFigure key={mood} mood={mood} width={width} />
}

function KuroFigure({ mood, width }: { mood: Mood; width: number }) {
  const figureId = useId()
  const imgRef = useRef<HTMLImageElement>(null)
  const [loaded, setLoaded] = useState(false)
  const [started, setStarted] = useState(false)
  const topId = useSyncExternalStore(subscribePagePup, getTopPagePup, getTopPagePup)
  const isTop = loaded && topId === figureId
  const life = LIFE[mood]
  const portrait = PORTRAIT[mood]

  useLayoutEffect(() => {
    const img = imgRef.current
    if (img?.complete && img.naturalWidth > 0) setLoaded(true)
  }, [])

  useLayoutEffect(() => {
    if (!loaded) {
      releasePagePup(figureId)
      return
    }
    acquirePagePup(figureId)
    return () => releasePagePup(figureId)
  }, [loaded, figureId])

  useEffect(() => {
    if (!isTop) {
      setStarted(false)
      return
    }
    if (started) return
    const start = () => {
      if (document.visibilityState === 'visible') setStarted(true)
    }
    start()
    document.addEventListener('visibilitychange', start)
    return () => document.removeEventListener('visibilitychange', start)
  }, [isTop, started])

  const animating = isTop && started
  const rootClass = `pup ${isTop ? 'pup-visible' : 'pup-hidden'}`
  return (
    <span data-pup="" aria-hidden="true" style={{ width, height: width }} className={rootClass}>
      <span className={`pup-layer ${animating ? life.head : ''}`.trim()}>
        <img
          ref={imgRef}
          src={portrait[0]}
          srcSet={srcsetOf(portrait)}
          sizes={`${width}px`}
          alt=""
          width={256}
          height={256}
          draggable={false}
          decoding="async"
          onLoad={() => setLoaded(true)}
          onError={() => {
            setLoaded(false)
            setStarted(false)
            releasePagePup(figureId)
          }}
          className="pup-img"
        />
        {life.eyes.map((eyes) => (
          <EyeFrame
            key={eyes.art[0]}
            artPair={eyes.art}
            width={width}
            animation={animating ? eyes.animation : undefined}
          />
        ))}
      </span>
      {life.ball && (
        <span className={`pup-ball ${mood === 'puzzled' ? 'pup-ball-left' : ''} ${animating ? life.ball : ''}`.trim()}>
          <TennisBall seams={animating ? life.seams : undefined} />
        </span>
      )}
    </span>
  )
}

export function KuroSidebarPeek() {
  const [ready, setReady] = useState(false)
  const pagePupActive = useSyncExternalStore(subscribePagePup, getPagePupActive, getPagePupActive)
  const headRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const imgs = [...(headRef.current?.querySelectorAll('img') ?? [])]
    if (imgs.length === 0) return
    let cancelled = false
    void Promise.all(imgs.map((img) => img.decode().catch(() => undefined))).then(() => {
      if (!cancelled && imgs[0].complete && imgs[0].naturalWidth > 0) {
        setReady(true)
      }
    })
    return () => {
      cancelled = true
    }
  }, [])

  const showPeek = ready && !pagePupActive

  return (
    <div className="sidebar-pup-stage" data-active={showPeek ? '' : undefined} aria-hidden="true">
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
  const imgRef = useRef<HTMLImageElement>(null)

  useLayoutEffect(() => {
    const img = imgRef.current
    if (img?.complete && img.naturalWidth > 0) setLoaded(true)
  }, [])

  return (
    <img
      ref={imgRef}
      src={artPair[0]}
      srcSet={srcsetOf(artPair)}
      sizes={`${width}px`}
      alt=""
      width={256}
      height={256}
      draggable={false}
      decoding="async"
      onLoad={() => setLoaded(true)}
      onError={() => setLoaded(false)}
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
