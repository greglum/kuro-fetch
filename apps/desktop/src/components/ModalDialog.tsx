import { useEffect, useRef, type ReactNode } from 'react'

interface ModalDialogProps {
  open: boolean
  title: string
  onClose: () => void
  closeDisabled?: boolean
  children: ReactNode
  footer?: ReactNode
}

export function ModalDialog({
  open,
  title,
  onClose,
  closeDisabled,
  children,
  footer,
}: ModalDialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null)
  const openerRef = useRef<HTMLElement | null>(null)
  const backdropDownRef = useRef(false)

  useEffect(() => {
    const el = dialogRef.current
    if (!el || !open) return
    openerRef.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null
    if (!el.open) {
      el.showModal()
      const firstInput = el.querySelector<HTMLElement>(
        '.kf-dialog-body input:not([disabled]), .kf-dialog-body select:not([disabled]), .kf-dialog-body textarea:not([disabled])',
      )
      firstInput?.focus()
    }
    return () => {
      if (el.open) el.close()
      const opener = openerRef.current
      if (opener && opener.isConnected) {
        opener.focus()
      }
      openerRef.current = null
    }
  }, [open])

  return (
    <dialog
      ref={dialogRef}
      className="kf-dialog"
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault()
        if (!closeDisabled) onClose()
      }}
      onPointerDown={(e) => {
        backdropDownRef.current = e.target === dialogRef.current
      }}
      onClick={(e) => {
        const wasBackdropDown = backdropDownRef.current
        backdropDownRef.current = false
        if (wasBackdropDown && e.target === dialogRef.current && !closeDisabled) onClose()
      }}
    >
      {open && (
        <>
          <div className="kf-dialog-head">
            <h2>{title}</h2>
            <button
              type="button"
              className="icon-btn"
              disabled={closeDisabled}
              onClick={onClose}
              aria-label={`Close ${title}`}
            >
              ×
            </button>
          </div>
          <div className="kf-dialog-body">{children}</div>
          {footer && <div className="kf-dialog-foot">{footer}</div>}
        </>
      )}
    </dialog>
  )
}
