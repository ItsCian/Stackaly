import { m } from '@/paraglide/messages.js';

// Left panel of the sign-up page: illustration + quote.
// Hidden below lg: on a phone, the form comes first.
// To use a real photo instead, replace the <svg> with
// <img src={photo} alt="" className="absolute inset-0 size-full object-cover" />
export function AuthAside() {
  return (
    <aside className="relative hidden flex-col justify-end overflow-hidden bg-[#1630b8] p-14 text-white lg:flex lg:w-[44%]">
      <svg
        aria-hidden="true"
        viewBox="0 0 600 1000"
        preserveAspectRatio="xMidYMid slice"
        className="absolute inset-0 size-full"
      >
        <defs>
          <linearGradient id="aside-sky" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#1630b8" />
            <stop offset="0.6" stopColor="#3355ff" />
          </linearGradient>
          <linearGradient id="aside-shell-a" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="#f4f6ff" />
            <stop offset="0.45" stopColor="#c9d3ff" />
            <stop offset="1" stopColor="#2a3fb8" />
          </linearGradient>
          <linearGradient id="aside-shell-b" x1="1" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#dce3ff" />
            <stop offset="0.5" stopColor="#6179ff" />
            <stop offset="1" stopColor="#0d1a66" />
          </linearGradient>
          {/* Darkens the bottom so the white quote stays readable */}
          <linearGradient id="aside-shade" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="#0b1440" stopOpacity="0" />
            <stop offset="1" stopColor="#0b1440" stopOpacity="0.85" />
          </linearGradient>
        </defs>
        <rect width="600" height="1000" fill="url(#aside-sky)" />
        <circle cx="478" cy="168" r="34" fill="#cfff4a" />
        <path
          d="M-60 430 C 120 300, 420 300, 680 520 L 680 1000 L -60 1000 Z"
          fill="url(#aside-shell-a)"
        />
        <path
          d="M-60 470 C 140 350, 400 350, 680 560"
          stroke="#fff"
          strokeOpacity="0.55"
          strokeWidth="2"
          fill="none"
        />
        <path
          d="M-60 520 C 150 410, 390 420, 680 620"
          stroke="#fff"
          strokeOpacity="0.25"
          strokeWidth="1.5"
          fill="none"
        />
        <path
          d="M220 1000 C 260 760, 420 600, 680 540 L 680 1000 Z"
          fill="url(#aside-shell-b)"
        />
        <path
          d="M250 1000 C 300 790, 440 650, 680 590"
          stroke="#fff"
          strokeOpacity="0.4"
          strokeWidth="1.5"
          fill="none"
        />
        <path
          d="M-60 760 C 80 700, 200 720, 300 800 C 360 850, 380 920, 380 1000 L -60 1000 Z"
          fill="#0d1a66"
          fillOpacity="0.35"
        />
        <rect y="520" width="600" height="480" fill="url(#aside-shade)" />
      </svg>

      <figure className="relative flex max-w-md flex-col gap-4">
        <blockquote className="font-heading text-3xl leading-tight font-semibold tracking-tight">
          {m.register_quote()}
        </blockquote>
        <figcaption className="text-[15px] text-white/85">
          — {m.register_quote_author()},{' '}
          <cite className="italic">{m.register_quote_source()}</cite>
        </figcaption>
      </figure>
    </aside>
  );
}
