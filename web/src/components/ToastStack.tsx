import type { ToastItem } from '../store/useAppStore';

export function ToastStack({ toasts }: { toasts: ToastItem[] }) {
  if (toasts.length === 0) return null;
  return (
    <div className="toast-stack" aria-live="polite">
      {toasts.map((item) => (
        <div
          key={item.id}
          className={`toast-item${item.tone === 'error' ? ' error' : ''}`}
          data-testid="toast-item"
        >
          {item.text}
        </div>
      ))}
    </div>
  );
}
