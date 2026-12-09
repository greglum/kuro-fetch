export function KuroFetchMark({ size = 22 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      className="brand-mark"
      aria-hidden="true"
    >
      <path d="M6 3H15L21 9V18A3 3 0 0 1 18 21H6A3 3 0 0 1 3 18V6A3 3 0 0 1 6 3Z" fill="var(--primary)" />
      <path d="M15 3L21 9H17A2 2 0 0 1 15 7Z" fill="var(--primary-foreground)" />
      <path
        d="M6 12H18M10 12V17M14 12V17"
        stroke="var(--primary-foreground)"
        strokeWidth="2"
      />
    </svg>
  )
}
