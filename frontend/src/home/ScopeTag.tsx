// The small tag on a Home card that says what its numbers cover (#573, board 80):
// "Nov 2026", "Today", "Next 13 weeks". Every card follows the filter bar; a card
// that can't (cash looks forward, alerts are live) says what it shows instead.
export function ScopeTag({ text }: { text: string }) {
  return (
    <span className="inline-flex items-center gap-1 whitespace-nowrap rounded-md border border-slate-200 bg-slate-50 px-1.5 text-xs font-medium text-slate-600 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-400">
      <svg aria-hidden="true" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
        <rect x="3" y="5" width="18" height="16" rx="2" />
        <path d="M3 10h18M8 3v4M16 3v4" />
      </svg>
      {text}
    </span>
  );
}
