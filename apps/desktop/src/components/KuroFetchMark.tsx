export function KuroFetchMark({ size = 24 }: { size?: number }) {
  return (
    <img
      src="/images/brand/logo-round-64.webp"
      srcSet="/images/brand/logo-round-64.webp 1x, /images/brand/logo-round-128.webp 2x"
      alt=""
      width={size}
      height={size}
      draggable={false}
      decoding="async"
      className="brand-mark"
      aria-hidden="true"
    />
  )
}
