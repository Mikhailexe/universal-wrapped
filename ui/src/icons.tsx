/** Small line icons for the floating nav rail. Stroke-only, currentColor. */
const PATHS: Record<string, React.ReactNode> = {
  spotify: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M7.2 9.4c3.2-1 6.7-.6 9.6 1.2M8 12.8c2.6-.8 5.4-.4 7.8 1M8.7 16c2-.5 4-.2 5.8.9" />
    </>
  ),
  youtube: (
    <>
      <rect x="2.8" y="6" width="18.4" height="12" rx="3.6" />
      <path d="M10.6 9.8l4.4 2.2-4.4 2.2z" fill="currentColor" stroke="none" />
    </>
  ),
  github: (
    <>
      <circle cx="7" cy="6" r="2.2" />
      <circle cx="7" cy="18" r="2.2" />
      <circle cx="17" cy="9" r="2.2" />
      <path d="M7 8.2v7.6M17 11.2c0 3.2-4.4 3.2-6.6 4.2" />
    </>
  ),
  screen: (
    <>
      <rect x="2.8" y="4.5" width="18.4" height="11.5" rx="2.2" />
      <path d="M9 20h6M12 16v4" />
    </>
  ),
  dashboard: (
    <>
      <rect x="3" y="3" width="7.2" height="7.2" rx="1.8" />
      <rect x="13.8" y="3" width="7.2" height="7.2" rx="1.8" />
      <rect x="3" y="13.8" width="7.2" height="7.2" rx="1.8" />
      <rect x="13.8" y="13.8" width="7.2" height="7.2" rx="1.8" />
    </>
  ),
  stats: (
    <>
      <path d="M4 20V11M10 20V5M16 20v-6M22 20H2" />
    </>
  ),
  wrapped: (
    <>
      <path d="M11 3.5l1.9 4.9 4.9 1.9-4.9 1.9L11 17.1 9.1 12.2 4.2 10.3l4.9-1.9z" />
      <path d="M18 15.5l.9 2.2 2.2.9-2.2.9-.9 2.2-.9-2.2-2.2-.9 2.2-.9z" />
    </>
  ),
  data: (
    <>
      <ellipse cx="12" cy="6" rx="7.2" ry="2.9" />
      <path d="M4.8 6v6c0 1.6 3.2 2.9 7.2 2.9s7.2-1.3 7.2-2.9V6M4.8 12v6c0 1.6 3.2 2.9 7.2 2.9s7.2-1.3 7.2-2.9v-6" />
    </>
  ),
};

export function Icon({ name, size = 18 }: { name: string; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {PATHS[name] ?? PATHS.stats}
    </svg>
  );
}
